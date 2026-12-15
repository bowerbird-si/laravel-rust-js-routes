# Threat model: `laravel-rust-js-routes`

## Scope and assets

`laravel-rust-js-routes` exports named Laravel for Rust routes to browser JavaScript via:

1. Inline HTML `<script>` elements (`BladeRouteGenerator`, `@routes` in `oxblade`), optionally
   carrying a CSP `nonce` attribute and the bundled `ziggy-js` `route()` helper.
2. JSON `<script id="ziggy-routes-json" type="application/json">` elements and HTTP JSON responses.
3. Generated ES module (`.js`) and TypeScript declaration (`.d.ts`) files written by `ziggy:generate`.

Assets to protect:

- **HTML/JavaScript integrity**: route metadata (names, URIs, domains, `wheres`, `bindings`,
  `defaults`, base URL) and CSP nonces must not break out of `<script>` elements or HTML attributes
  when rendered by the built-in formatters, and valid route names such as `__proto__` must remain
  own enumerable keys rather than mutating object prototypes.
- **Route confidentiality (configured exclusions)**: routes excluded by `except`, omitted by
  `only`, or outside a requested group must not be exported to clients.
- **Filesystem boundary**: `ziggy:generate` relative output paths must stay inside the canonical
  application base directory (without traversing or overwriting symlinks) unless `--realpath` is
  explicitly requested.
- **Bundled JavaScript provenance**: the shipped `ziggy-js` v2.7.0 assets (and their bundled
  `qs-esm` v8.0.2 dependency) must match the pinned upstream commit byte for byte.

## Trust boundaries

| Input | Trust level | Handling |
| --- | --- | --- |
| Route definitions & `RouteTable` | Application-defined, may include dynamic `defaults` or request origin | Escaped for `<script>` contexts by every built-in HTML/JS renderer |
| Request origin (`Host` / `X-Forwarded-Host`) | Untrusted unless constrained by Laravel trusted proxies | Normalized; control characters rejected; escaped before embedding |
| CSP `nonce` passed to `@routes` / `BladeOptions` | Application-supplied, sometimes sourced from headers or middleware | Strictly validated against ASCII `[A-Za-z0-9+/=_-]` (max 512 bytes) for executable scripts; ignored in JSON-only mode |
| Custom `OutputFormatters` callbacks | Trusted application code | Receive `&RoutePayload` directly and are responsible for escaping their own output (`payload.to_script_json()` is provided) |
| Filter configuration (`only`, `except`, `groups`) | Application-defined | Global `only` and `except` always apply alongside any group; mixed/unknown/empty groups fail closed |
| CLI output paths (`ziggy:generate`) | Operator/build-tool input | Rejects `..`, drive prefixes, and symlinks inside `base_path` unless `--realpath` is set |
| `@routes` Blade arguments | Template author / view data | Typed validation, list cap (256), rejected in plain-text views |

## Threats and mitigations

### T1: `<script>` breakout, line-terminator injection, and `__proto__` prototype mutation

- **Vector**: Route metadata containing `</script>`, `<!--`, `<script`, U+2028, U+2029, or a route
  named `__proto__` could close a `<script>` tag, corrupt JS parsing, or invoke the Annex B
  `__proto__` setter on an object literal.
- **Mitigation**: All built-in renderers (`render_script`, `render_merge_script`,
  `render_json_tag`, `render_file`) pass serialized JSON through `escape_script_json` (`\u003C`,
  `\u003E`, `\u0026`, `\u2028`, `\u2029`). When any key (including nested keys inside `defaults`)
  is `"__proto__"`, executable JS outputs initialize with `JSON.parse(...)`; merge scripts use
  `Object.defineProperties(..., Object.getOwnPropertyDescriptors(...))` and generated ES modules
  always merge `window.Ziggy.routes` with `Object.defineProperty` over `Object.entries(...)`.
- **Verification**: `tests/security.rs::script_outputs_escape_script_close_html_comments_and_unicode_line_terminators`,
  `tests/security.rs::proto_route_name_preserves_own_enumerable_key_in_js_outputs`, and
  `fuzz/fuzz_targets/script_escape.rs`.

### T2: HTML attribute breakout via CSP `nonce`

- **Vector**: Unvalidated characters such as `"`, `'`, `<`, `>`, whitespace, or control characters
  in a nonce value could break out of `nonce="..."` and inject HTML attributes or elements.
- **Mitigation**: `validate_nonce` allows only ASCII alphanumeric characters and `+/=_-`, up to
  512 bytes, returning `Error::InvalidNonce` otherwise. Validation runs before mutating per-render
  state. JSON-only mode (`<script type="application/json">`) omits the `nonce` attribute.
- **Verification**: `tests/security.rs::csp_nonce_rejects_attribute_breakout_and_control_characters`,
  `tests/blade.rs::routes_directive_rejects_invalid_nonces_unknown_args_and_plain_text`, and
  `fuzz/fuzz_targets/script_escape.rs`.

### T3: Unintended route disclosure via filter misconfiguration or stale caches

- **Vector**: Setting both `only` and `except`, mixing `!` patterns in `except`, requesting an
  unknown or empty group, omitting a group on a pre-grouped `BladeRouteGenerator`, reusing a
  `RouteCache` across collections or middleware settings, or racing `set_routes()` against an
  in-flight export could expose excluded or withdrawn routes.
- **Mitigation**:
  - Global `only` and `except` always apply together, even when a group is selected.
  - `except` strips leading `!` consistently so adding an exclusion never restores routes.
  - Empty `only`, empty group lists (`@routes([])`), empty group names (`--group ""`), and any
    unconfigured group name in a single or multi-group selection export an empty route map.
  - `BladeRouteGenerator::generate` preserves the base exporter's group when `options.group` is `None`.
  - `RouteCache` keys hits by `(collection_id, middleware_filter)` where `RouteCollection` allocates
    a fresh identity on `Clone`, `push`, and `extend`, and `JsRoutesService` stores its collection
    behind `Arc` and replaces collection and cache atomically under one `RwLock`.
  - `from_route_table` skips closures, non-handler targets, and built-in framework handler prefixes
    (`laravel::workflow::`, `laravel::broadcast::`, `laravel::routing::`, `laravel_workflow::`,
    `laravel_http::`, `laravel_core::`, `laravel_broadcast::`) unless explicitly aliased.
- **Verification**: `tests/security.rs::route_filtering_fails_closed_and_never_leaks_excluded_routes`,
  `tests/security.rs::blade_generator_preserves_base_exporter_group_when_options_omit_group`,
  `tests/security.rs::route_cache_is_scoped_to_collection_and_middleware_policy`,
  `tests/laravel.rs::concurrent_route_reload_never_publishes_withdrawn_routes_into_cache`,
  `fuzz/fuzz_targets/filter_routes.rs`, and `fuzz/fuzz_targets/blade_args.rs`.

### T4: Cross-request state leak in concurrent servers

- **Vector**: Sharing a mutable `generated` flag across concurrent HTTP requests would emit
  `Object.assign(Ziggy.routes, ...)` without defining `const Ziggy`.
- **Mitigation**: `BladeRouteGenerator` holds per-instance state and the `oxblade` `@routes`
  directive stores its flag in `oxblade`'s per-render `StackContext::once` store.
- **Verification**: `tests/blade.rs::routes_directive_isolates_separate_renders_and_shares_render_state`.

### T5: Path traversal and symlink escape in `ziggy:generate`

- **Vector**: A relative output path containing `..` or traversing a symlink inside `base_path`
  could overwrite files outside the project root, or a failing `--types` step could leave a
  half-written `.js` file.
- **Mitigation**: Without `--realpath`, `generate_files` rejects `..` and drive prefixes, opens a
  capability-confined directory handle (`cap_std::fs::Dir`) for canonical `base_path`, walks
  subdirectories via handle-anchored `symlink_metadata` / `create_dir` / `open_dir` rejecting
  symlinks, validates and renders all outputs before writing any file, preserves existing Unix file
  permission bits on rewrite, and commits each file atomically via handle-anchored `create_new` +
  `rename`. Generating both `.js` and `.d.ts` commits the two files sequentially.
- **Verification**: `tests/security.rs::relative_output_path_rejects_parent_traversal` and
  `tests/security.rs::relative_output_rejects_symlinks_and_avoids_partial_writes_on_error`.

### T6: Bundled `ziggy-js` asset integrity

- **Vector**: Drift or accidental modification of the bundled JavaScript helper.
- **Mitigation**: Assets are synced verbatim from the pinned `tightenco/ziggy` v2.7.0 commit via
  `scripts/sync-ziggy-js.py` and verified against `PROVENANCE.json` SHA-256 digests. Third-party
  notices for `tightenco/ziggy` (MIT) and `qs-esm` v8.0.2 (BSD-3-Clause) are preserved in `NOTICE`.
- **Verification**: `tests/security.rs::shipped_ziggy_js_assets_match_provenance_and_are_script_safe`
  and `python3 scripts/sync-ziggy-js.py --check`.

## Residual application responsibilities

- **Authorization**: Filtering routes out of client-side output is defense in depth only. Every
  non-public route must enforce authentication and authorization on the server.
- **CSP nonce entropy**: Applications must generate a fresh, cryptographically random nonce per
  HTTP response and send the matching `Content-Security-Policy` header.
- **Trusted proxies**: Configure Laravel for Rust's trusted proxies so `Context::origin()` cannot
  be spoofed via untrusted `X-Forwarded-*` headers.
- **Custom formatters**: Any custom `OutputFormatters` callback is responsible for escaping JSON
  (using `payload.to_script_json()`) and validating any custom attributes it writes.
