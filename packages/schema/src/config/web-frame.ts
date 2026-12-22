export * as ConfigWebFrame from "./web-frame.js"

import { Schema } from "effect"
import { optional } from "../schema.js"

export class Info extends Schema.Class<Info>("Config.WebFrame")({
  allowList: Schema.String.pipe(Schema.Array, optional).annotate({
    description:
      "Origins (optionally with a path prefix, such as http://127.0.0.1:5000/preview/) that plugin ui.webFrame nodes may load. Only the global config counts; project and remote configs cannot loosen it.",
  }),
}) {}
