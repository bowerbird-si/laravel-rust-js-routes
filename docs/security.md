# Security

Trust boundaries, HTML `<script>` escaping, CSP nonce validation, fail-closed route filtering, symlink-safe writes, and application responsibilities for `laravel-rust-js-routes`.

## What this package enforces

1. **HTML `<script>` context escaping (built-in renderers):** The built-in renderers (`render_script`, `render_merge_script`, `render_json_tag`, `render_file`) escape `<` (`\u003C`), `>` (`\u003E`), `&` (`\u0026`), U+2028 (`\u2028`), and U+2029 (`\u2029`). When any key is `__proto__`, executable JS outputs use `JSON.parse` and `Object.defineProperties` so the route remains an own enumerable property without altering object prototypes. Custom `OutputFormatters` callbacks receive `&RoutePayload` directly and are responsible for escaping their own output (`payload.to_script_json()` is provided).
2. **Strict CSP nonce validation:** Nonces passed to `BladeOptions::with_nonce` or `@routes(nonce: ...)` for executable script tags must contain only ASCII `[A-Za-z0-9+/=_-]` and be at most 512 bytes. Invalid nonces return `Error::InvalidNonce` before mutating per-render state. JSON-only mode (`<script type="application/json">`) omits the `nonce` attribute and does not execute script.
3. **Fail-closed route filtering:**
   - Global `only` and `except` filters apply together and remain enforced even when a named group is selected.
   - Leading `!` prefixes in `except` lists are normalized consistently so adding an exclusion never restores routes.
   - Passing an empty `only` list, empty group list (`@routes([])`), empty group name, or any unconfigured group name exports an empty route set.
   - `from_route_table` skips anonymous closures, non-handler targets, and built-in framework handler prefixes (`laravel::workflow::`, `laravel::broadcast::`, `laravel::routing::`, `laravel_workflow::`, `laravel_http::`, `laravel_core::`, `laravel_broadcast::`) unless explicitly aliased.
4. **Relative output path containment:** Without `--realpath`, `ziggy:generate` rejects `..` segments, drive prefixes, and symlinks in any traversed parent or destination file, validates all outputs before writing any file, and writes atomically inside the canonical `base_path`.
5. **Concurrent isolation and atomic reloads:** Per-request `BladeRouteGenerator` instances, `oxblade`'s per-render `@once` state, collection- and middleware-scoped `RouteCache`, and atomic `JsRoutesService::set_routes` prevent cross-request or stale-cache leaks.
6. **Bundled JS verification:** The shipped `ziggy-js` v2.7.0 helper (and bundled `qs-esm` v8.0.2) is synced verbatim from the pinned upstream commit and verified against SHA-256 digests in `PROVENANCE.json`.

## What your application must still do

- **Enforce server-side authorization:** Excluding a route from `Ziggy` keeps its name and URI out of HTML source, but it is not access control. Protect every non-public endpoint with authentication and authorization middleware.
- **Generate cryptographic CSP nonces per request:** Reuse of static nonces weakens CSP. Generate a fresh random base64 nonce on each response and include it in your `Content-Security-Policy` header.
- **Configure trusted proxies:** When running behind a reverse proxy or load balancer, configure Laravel for Rust's trusted proxies so `Context::origin()` uses trusted host and scheme headers.
- **Escape custom formatter output:** If you override any formatter in `OutputFormatters`, escape embedded JSON with `payload.to_script_json()`.

## Threat model and vulnerability reporting

See the [threat model](../design/threat-model.md) for the full threat table and verification mapping. To report a security issue privately, follow the [security policy](../SECURITY.md).
