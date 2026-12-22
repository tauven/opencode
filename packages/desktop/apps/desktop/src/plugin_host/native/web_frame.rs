//! `ui.webFrame`: an embedded `http(s)` page in a sandboxed `<iframe>` on the web client (`wasm32`).
//!
//! The web client hosts the frame in a Rune [`NativeView`](rune::NativeView) slot, so the iframe is
//! clipped to the node's layout box. Only addresses matching the global `webFrame.allowList` (origin
//! plus optional path prefix) load, and the opencode server's own origin never does. The desktop
//! client has no web frame and draws a placeholder.

use rune::{El, TextStyle, el, text};
use rune_psychoscript::NodeArgs;

use crate::plugin_host::cx;

pub fn node(a: &mut NodeArgs) -> Result<El, String> {
    let src = a.string("src").map(str::to_owned).ok_or_else(|| "ui.webFrame needs a src".to_owned())?;
    if parse_url(&src).is_none() {
        return Err("ui.webFrame src must be an http or https URL".into());
    }
    let title = a.string("title").unwrap_or("").to_owned();
    // Same plugin, surface and key reuse the live iframe; matching `ui.splitPane` and `ui.dropZone`.
    let frame_key = a.string("key").map(str::to_owned).unwrap_or_else(|| src.clone());
    let plugin = cx::rendering().map(|id| id.to_string()).unwrap_or_default();
    let state_key = crate::plugin_host::ui::tooltip::with_current_surface(|surface| {
        [&plugin, ":", surface, ":", frame_key.as_str()].concat()
    });

    #[cfg(target_arch = "wasm32")]
    {
        let allow_list = crate::plugin_host::services::app_meta::web_frame_allow_list();
        if !allow_list_permits(&src, &allow_list, &own_origins()) {
            return Ok(notice(a, "This address is not allowed."));
        }
        web::frame(&src, &title, state_key)
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        let _ = (state_key, title);
        Ok(notice(a, "Preview only in the web client."))
    }
}

fn notice(a: &NodeArgs, message: &str) -> El {
    let p = crate::palette::pal(a.dark());
    let label = text(message).font(TextStyle::new(13.0, 440.0)).color(p.muted);
    el().w_full().h_full().padding(16.0).center().child(label)
}

/// Parses an `http`/`https` address without embedded credentials. Using the URL parser keeps dot
/// segments and percent-encoding normalised the same way the browser will load them.
fn parse_url(input: &str) -> Option<url::Url> {
    let url = url::Url::parse(input.trim()).ok()?;
    if !matches!(url.scheme(), "http" | "https") || !url.username().is_empty() || url.password().is_some() {
        return None;
    }
    url.host_str()?;
    Some(url)
}

fn same_origin(a: &url::Url, b: &url::Url) -> bool {
    a.scheme() == b.scheme()
        && a.host_str() == b.host_str()
        && a.port_or_known_default() == b.port_or_known_default()
}

/// The page's origin and the connected opencode server's origin, which no frame may load.
#[cfg(target_arch = "wasm32")]
fn own_origins() -> Vec<url::Url> {
    let page = web_sys::window()
        .and_then(|window| window.location().href().ok())
        .and_then(|href| parse_url(&href));
    let server = cx::with_app(|app| match &*app.source {
        crate::Source::Live { server, .. } => parse_url(&server.base),
        crate::Source::Fixture => None,
    })
    .flatten();
    page.into_iter().chain(server).collect()
}

/// Same origin and optional path prefix; the app's own origins never match.
#[cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]
fn allow_list_permits(src: &str, allow_list: &[String], own_origins: &[url::Url]) -> bool {
    let Some(src) = parse_url(src) else {
        return false;
    };
    if own_origins.iter().any(|own| same_origin(own, &src)) {
        return false;
    }
    allow_list.iter().any(|entry| {
        let Some(entry) = parse_url(entry) else {
            return false;
        };
        if entry.query().is_some() || entry.fragment().is_some() || !same_origin(&entry, &src) {
            return false;
        }
        let prefix = entry.path();
        if prefix == "/" {
            return true;
        }
        if prefix.ends_with('/') {
            src.path().starts_with(prefix)
        } else {
            src.path() == prefix || src.path().starts_with(&format!("{prefix}/"))
        }
    })
}

#[cfg(target_arch = "wasm32")]
mod web {
    use std::cell::RefCell;
    use std::collections::HashMap;

    use rune::{El, el};

    struct Frame {
        view: rune::NativeView,
        iframe: web_sys::Element,
        src: String,
        title: String,
    }

    const MAX_LIVE_FRAMES: usize = 64;

    thread_local! {
        /// Live frames by plugin and node key.
        static FRAMES: RefCell<HashMap<String, Frame>> = RefCell::new(HashMap::new());
    }

    pub(super) fn frame(src: &str, title: &str, state_key: String) -> Result<El, String> {
        let view = FRAMES.with(|frames| -> Result<rune::NativeView, String> {
            let mut map = frames.borrow_mut();
            if let Some(frame) = map.get_mut(&state_key) {
                if frame.src != src {
                    frame.src.clear();
                    frame.src.push_str(src);
                    let _ = frame.iframe.set_attribute("src", src);
                }
                if frame.title != title {
                    frame.title.clear();
                    frame.title.push_str(title);
                    let _ = frame.iframe.set_attribute("title", if title.is_empty() { "Web frame" } else { title });
                }
                return Ok(frame.view.clone());
            }
            if map.len() >= MAX_LIVE_FRAMES {
                // A mounted element keeps its own view clone and gets a fresh entry on its next render.
                map.clear();
            }
            let iframe = create_iframe(src, title)?;
            let view = rune::NativeView::new();
            if !view.attach_element(&iframe) {
                return Err("ui.webFrame could not attach the frame to the page".into());
            }
            view.set_occupied(true);
            map.insert(
                state_key.clone(),
                Frame { view: view.clone(), iframe, src: src.to_owned(), title: title.to_owned() },
            );
            Ok(view)
        })?;
        let view_id = view.id().get();
        let mounted_key = state_key;
        let slot = el().w_full().h_full().native_view(&view).on_unmount_any(move |_tx| {
            FRAMES.with(|frames| {
                let mut map = frames.borrow_mut();
                if map.get(&mounted_key).is_some_and(|frame| frame.view.id().get() == view_id) {
                    map.remove(&mounted_key);
                }
            });
        });
        Ok(slot)
    }

    fn create_iframe(src: &str, title: &str) -> Result<web_sys::Element, String> {
        let document = web_sys::window().and_then(|window| window.document()).ok_or("ui.webFrame needs a document")?;
        let iframe = document.create_element("iframe").map_err(|_| "ui.webFrame could not create an iframe")?;
        // Fixed by the host: scripts, same-origin (so local dev servers work) and forms; never top navigation or popups.
        let _ = iframe.set_attribute("sandbox", "allow-scripts allow-same-origin allow-forms");
        let _ = iframe.set_attribute("title", if title.is_empty() { "Web frame" } else { title });
        let _ = iframe.set_attribute("src", src);
        let _ = iframe.set_attribute("style", "border:0;width:100%;height:100%;display:block;background:transparent");
        Ok(iframe.into())
    }
}
