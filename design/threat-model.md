# Threat model: `laravel-rust-js-routes`

## Scope and assets

`laravel-rust-js-routes` exports named Laravel for Rust routes to browser JavaScript via:

1. Inline HTML `<script>` elements (`BladeRouteGenerator`, `@routes` in `oxblade`), optionally
   carrying a CSP `nonce` attribute and the bundled `ziggy-js` `route()` helper.
2. JSON `<script id="ziggy-routes-json" type="application/json">` elements and HTTP JSON responses.
3. Generated ES module (`.js`) and TypeScript declaration (`.d.ts`) files written by `ziggy:generate`.

Assets to protect:

- **HTML/JavaScript integrity**: route metadata (names, URIs, domains, `wheres`, `bindings`,
  `defaults`, base URL) and CSP nonces must never break out of `<script>` elements or HTML
  attributes.
- **Route confidentiality (configured exclusions)**: routes excluded by `except`, omitted by
  `only`, or outside a requested group must not be exported to clients.
- **Filesystem boundary**: `ziggy:generate` relative output paths must stay inside the application
  base directory unless `--realpath` is explicitly requested.
- **Bundled JavaScript provenance**: the shipped `ziggy-js` v2.7.0 assets must match the pinned
  upstream commit byte for byte.

## Trust boundaries

| Input | Trust level | Handling |
| --- | --- | --- |
| Route definitions & `RouteTable` | Application-defined, may include dynamic `defaults` or request origin | Escaped for `<script>` contexts on every HTML/JS output |
| Request origin (`Host` / `X-Forwarded-Host`) | Untrusted unless constrained by Laravel trusted proxies | Normalized; control characters rejected; escaped before embedding |
| CSP `nonce` passed to `@routes` / `BladeOptions` | Application-supplied, sometimes sourced from headers or middleware | Strictly validated against `[A-Za-z0-9+/=._-]` (max 512 bytes) |
| Filter configuration (`only`, `except`, `groups`) | Application-defined | Fail-closed evaluation; never widens access on conflict or typo |
| CLI output paths (`ziggy:generate`) | Operator/build-tool input | Rejects `..` traversal unless `--realpath` is set |
| `@routes` Blade arguments | Template author / view data | Typed validation, argument cap (256), rejected in plain-text views |

## Threats and mitigations

### T1: `<script>` breakout and JavaScript line-terminator injection

- **Vector**: A route URI, route name, domain, `where` constraint, default parameter, or base URL
  containing `</script>`, `<!--`, `<script`, U+2028, or U+2029 could terminate the `<script>` tag
  or corrupt JS parsing.
- **Mitigation**: `escape_script_json` replaces `<` with `\u003C`, `>` with `\u003E`, `&` with
  `\u0026`, U+2028 with `\u2028`, and U+2029 with `\u2029` across all serialized JSON payloads
  embedded in `<script>` elements (full, merge, JSON mode) and generated `.js` files.
- **Verification**: `tests/security.rs::script_outputs_escape_script_close_html_comments_and_unicode_line_terminators`
  and `fuzz/fuzz_targets/script_escape.rs`.

### T2: HTML attribute breakout via CSP `nonce`

- **Vector**: Unvalidated characters such as `"`, `'`, `<`, `>`, whitespace, or control characters
  in a nonce value could break out of `nonce="..."` and inject HTML attributes or elements.
- **Mitigation**: `validate_nonce` allows only ASCII alphanumeric characters and `+/=._-`, up to
  512 bytes, returning `Error::InvalidNonce` otherwise. Validation runs before mutating per-render
  state.
- **Verification**: `tests/security.rs::csp_nonce_rejects_attribute_breakout_and_control_characters`,
  `tests/blade.rs::routes_directive_rejects_invalid_nonces_unknown_args_and_plain_text`, and
  `fuzz/fuzz_targets/script_escape.rs`.

### T3: Unintended route disclosure via filter misconfiguration

- **Vector**: Setting both `only` and `except`, passing an empty `only` list, mistyping a group
  name, or auto-exporting internal framework handlers could expose excluded routes.
- **Mitigation**:
  - When both `only` and `except` are set (in config or CLI), both apply together.
  - Empty `only`, empty `filter([], true)`, or an unconfigured group name returns an empty route set.
  - `from_route_table` skips anonymous closures, non-handler targets, and internal `laravel::`
    framework handlers unless explicitly aliased.
- **Verification**: `tests/security.rs::route_filtering_fails_closed_and_never_leaks_excluded_routes`
  and `fuzz/fuzz_targets/filter_routes.rs`.

### T4: Cross-request state leak in concurrent servers

- **Vector**: A process-global `generated` boolean would race between concurrent HTTP requests,
  causing one request to emit `Object.assign(Ziggy.routes, ...)` without defining `const Ziggy`.
- **Mitigation**: `BladeRouteGenerator` holds per-instance state and the `oxblade` `@routes`
  directive stores its flag in `oxblade`'s per-render `StackContext::once` store.
- **Verification**: `tests/blade.rs::routes_directive_isolates_separate_renders_and_shares_render_state`.

### T5: Path traversal in `ziggy:generate`

- **Vector**: A relative output path containing `..` could overwrite files outside the project root.
- **Mitigation**: `resolve_output_path` rejects `Component::ParentDir` and drive prefixes unless
  `--realpath` is explicitly set.
- **Verification**: `tests/security.rs::relative_output_path_rejects_parent_traversal`.

### T6: Bundled `ziggy-js` asset integrity

- **Vector**: Drift or accidental modification of the bundled JavaScript helper.
- **Mitigation**: Assets are synced verbatim from the pinned `tightenco/ziggy` v2.7.0 commit via
  `scripts/sync-ziggy-js.py` and verified against `PROVENANCE.json` SHA-256 digests.
- **Verification**: `tests/security.rs::shipped_ziggy_js_assets_match_provenance_and_are_script_safe`
  and `python3 scripts/sync-ziggy-js.py --check`.

## Residual application responsibilities

- **Authorization**: Filtering routes out of client-side output is defense in depth only. Every
  non-public route must enforce authentication and authorization on the server.
- **CSP nonce entropy**: Applications must generate a fresh, cryptographically random nonce per
  HTTP response and send the matching `Content-Security-Policy` header.
- **Trusted proxies**: Configure Laravel for Rust's trusted proxies so `Context::origin()` cannot
  be spoofed via untrusted `X-Forwarded-*` headers.
