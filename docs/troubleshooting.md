# Troubleshooting

Diagnose common errors from CSP nonce validation, route filtering, handler naming, `@routes` rendering, and `ziggy:generate` output paths.

## `Error::InvalidNonce` when rendering `@routes`

- **Symptom:** Rendering `@routes(nonce: ...)` or calling `BladeRouteGenerator::generate` fails with `invalid CSP nonce`.
- **Cause:** The nonce contains quotes, spaces, angle brackets, control characters, or exceeds 512 bytes.
- **Fix:** Pass a raw base64, base64url, hex, or UUID token containing only ASCII letters, digits, or `+/=._-`. Pass `None` or an empty string to omit the `nonce` attribute.

## A route is missing from exported JSON or `ziggy.js`

- **Symptom:** A registered Laravel route does not appear in `Ziggy.routes`.
- **Cause:** One of four common reasons:
  1. The route uses an anonymous closure (`|| async { ... }`), view, or redirect target, which `from_route_table` skips unless aliased.
  2. The route is excluded by `JsRoutesConfig::except` or omitted by `only`.
  3. You requested a group name that does not exist in `JsRoutesConfig::groups` (unknown groups export an empty route set).
  4. `service.load_route_table(app.routes())` was not called after `app.boot().await`.
- **Fix:** Use a named async handler function (or `.name(handler, "route.name")`), verify your `only`/`except`/`groups` spelling, and call `service.load_route_table(app.routes())` after booting the application.

## `Error::InvalidPath` from `ziggy:generate`

- **Symptom:** `ziggy:generate ../frontend/ziggy.js` fails with `relative output path may not contain '..'`.
- **Cause:** Without `--realpath`, `ziggy:generate` confines writes to the application base path and rejects parent directory traversal.
- **Fix:** Write inside the application tree (for example `resources/js/ziggy.js`), or pass an explicit absolute path together with `--realpath`.

## `@routes` fails in a plain-text template

- **Symptom:** Rendering a plain-text `oxblade` template containing `@routes` returns a render error mentioning `plain-text view`.
- **Cause:** `@routes` writes raw HTML `<script>` markup, which is disallowed in plain-text views.
- **Fix:** Remove `@routes` from plain-text templates (such as plain-text emails) or use `JsRoutes::to_json()` where JSON data is needed.

## Repeated `@routes` emits `Object.assign` instead of `const Ziggy`

- **Symptom:** A second `@routes` directive in the same rendered page emits `Object.assign(Ziggy.routes,{...});` without `const Ziggy` or the `route()` function.
- **Cause:** This is intentional: within one render (or shared `oxblade::engine::RenderState`), only the first non-JSON `@routes` emits the full script and helper; later calls merge extra groups into `Ziggy.routes`.
- **Fix:** Ensure the first `@routes` call executes before any later `@routes` merge tags in document order.
