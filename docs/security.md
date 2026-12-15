# Security

Trust boundaries, HTML `<script>` escaping, CSP nonce validation, fail-closed route filtering, and application responsibilities for `laravel-rust-js-routes`.

## What this package enforces

1. **HTML `<script>` context escaping:** Every JSON payload embedded into `<script>` tags (`render_script`, `render_merge_script`, `render_json_tag`) and ES module files (`render_file`) escapes `<` (`\u003C`), `>` (`\u003E`), `&` (`\u0026`), U+2028 (`\u2028`), and U+2029 (`\u2029`). Route metadata, default parameters, and URLs cannot close a `<script>` element or inject HTML comments.
2. **Strict CSP nonce validation:** Nonces passed to `BladeOptions::with_nonce` or `@routes(nonce: ...)` must contain only `[A-Za-z0-9+/=._-]` and be at most 512 bytes. Invalid nonces return `Error::InvalidNonce` before mutating per-render state.
3. **Fail-closed route filtering:**
   - Setting both `only` and `except` applies both filters together so excluded routes are never exported.
   - Passing an empty `only` list or requesting an unconfigured group exports an empty route set.
   - `from_route_table` skips anonymous closures and internal `laravel::` framework handlers by default.
4. **Relative output path containment:** `ziggy:generate` rejects `..` parent traversal segments unless `--realpath` is explicitly supplied.
5. **Concurrent request isolation:** Per-request `BladeRouteGenerator` instances and `oxblade`'s per-render `@once` state prevent cross-request state leaks.
6. **Bundled JS verification:** The shipped `ziggy-js` v2.7.0 helper is synced verbatim from the pinned upstream commit and verified against SHA-256 digests in `PROVENANCE.json`.

## What your application must still do

- **Enforce server-side authorization:** Excluding a route from `Ziggy` keeps its name and URI out of HTML source, but it is not access control. Protect every non-public endpoint with authentication and authorization middleware.
- **Generate cryptographic CSP nonces per request:** Reuse of static nonces weakens CSP. Generate a fresh random base64 nonce on each response and include it in your `Content-Security-Policy` header.
- **Configure trusted proxies:** When running behind a reverse proxy or load balancer, configure Laravel for Rust's trusted proxies so `Context::origin()` uses trusted host and scheme headers.

## Threat model and vulnerability reporting

See the [threat model](../design/threat-model.md) for the full threat table and verification mapping. To report a security issue privately, follow the [security policy](../SECURITY.md).
