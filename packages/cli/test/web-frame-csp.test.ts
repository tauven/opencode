import { describe, expect, test } from "bun:test"
import { Schema } from "effect"
import { Document, Info } from "@opencode/schema/config"
import { cspFrameSources } from "../src/server-process"

const decodeInfo = Schema.decodeUnknownSync(Info, { errors: "all", onExcessProperty: "ignore" })

function document(info: unknown) {
  return new Document({ type: "document", info: decodeInfo(info) })
}

function config(allowList: readonly string[]) {
  return document({ webFrame: { allowList } })
}

describe("webFrame CSP frame-src", () => {
  test("derives sources from allowList entries and normalizes origins", () => {
    expect(
      cspFrameSources([
        config([
          "http://127.0.0.1:8000/preview/",
          "https://example.com/preview",
          "https://example.com",
          "https://example.com:443/secure",
          "http://127.0.0.1:8000/preview/",
        ]),
      ]),
    ).toEqual([
      "http://127.0.0.1:8000/preview/",
      "https://example.com/preview",
      "https://example.com/preview/",
      "https://example.com",
      "https://example.com/secure",
      "https://example.com/secure/",
    ])
    expect(cspFrameSources([config(["https://example.com/"])])).toEqual(["https://example.com"])
  })

  test("ignores entries the iframe node rejects", () => {
    expect(
      cspFrameSources([
        config([
          "https://example.com/path?query=1",
          "https://example.com/path#fragment",
          "https://user:pass@example.com/",
          "ftp://example.com/",
          "https://example.com/a;script-src",
          "https://example.com/a b",
          "not a url",
          "http://[::1]:5173/",
        ]),
      ]),
    ).toEqual(["http://[::1]:5173"])
  })

  test("uses the last document that defines webFrame", () => {
    const early = config(["https://early.example/"])
    expect(cspFrameSources([early])).toEqual(["https://early.example"])
    expect(cspFrameSources([early, config(["https://late.example/"])])).toEqual(["https://late.example"])
    expect(cspFrameSources([early, config([])])).toEqual([])
    expect(cspFrameSources([early, document({})])).toEqual(["https://early.example"])
  })
})
