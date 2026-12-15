# Configuration and reference

Configure route filtering, groups, middleware export, route naming, custom output formatters, `@routes` directive arguments, and `ziggy:generate` CLI options.

## `JsRoutesConfig`

`JsRoutesConfig` mirrors PHP's `config/ziggy.php`. Attach it to Laravel's `Config` with `config.set(...)` or pass it directly to `JsRoutes::new(...)`.

| Field | Builder method | PHP equivalent | Default |
| --- | --- | --- | --- |
| `only` | `.with_only([...])` | `ziggy.only` | `None` |
| `except` | `.with_except([...])` | `ziggy.except` | `None` |
| `groups` | `.with_group(name, [...])` | `ziggy.groups` | empty |
| `middleware` | `.with_middleware(...)` | `ziggy.middleware` | `MiddlewareFilter::None` |
| `skip_route_function` | `.with_skip_route_function(bool)` | `ziggy.skip-route-function` | `false` |
| `output_path` | `.with_output_path(path)` | `ziggy.output.path` | `resources/js/ziggy.js` |
| `types_path` | `.with_types_path(path)` | `ziggy.output.types-path` | `None` (`<stem>.d.ts`) |

### Filtering rules

- Wildcard `*` matches zero or more characters, case-sensitively (`posts.*` matches `posts.index` and `posts.show`).
- Leading `!` negates a pattern in inclusion lists (`["posts.*", "!posts.store"]` matches every `posts.*` route except `posts.store`). When all patterns in an inclusion list start with `!`, matching routes are excluded from the current route set.
- In `except` lists, any leading `!` is stripped consistently so adding another exclusion pattern never restores a previously excluded route.
- Global `only` and `except` filters always apply together, including when a named group is selected, so routes excluded by configuration are never exported.
- An empty `only` list, an empty group list (`@routes([])`), an empty group name (`--group ""`), or any unconfigured group name in a single or multi-group selection exports an empty route set.

## `RouteImportOptions`

Laravel for Rust identifies routes by their Rust handler function path instead of string names. `RouteImportOptions` controls how `from_route_table` maps each `RouteInfo` into a `RouteDefinition`:

| Method | Behaviour |
| --- | --- |
| `RouteImportOptions::new()` | Auto-names named Rust handler functions (`a::b::show` -> `a.b.show`), skipping closures, views, redirects, and built-in framework handler prefixes (`laravel::workflow::`, `laravel::broadcast::`, `laravel::routing::`, `laravel_workflow::`, `laravel_http::`, `laravel_core::`, `laravel_broadcast::`). |
| `.strip_prefix("my_app::handlers::")` | Strips matching module prefixes before replacing `::` with `.`. |
| `.name(handler_fn, "posts.show")` | Assigns a compile-checked explicit route name to a Rust handler function. |
| `.alias_handler("mod::fn", "posts.show")` | Assigns an explicit route name by handler path string. |
| `.with_auto_name_handlers(false)` | Exports only explicitly named routes. |
| `.with_binding("posts.show", "post", "slug")` | Adds a custom route-model binding field (scoped `{post:slug}` URI parameters are extracted automatically). |
| `.with_where("posts.show", "post", "[a-z0-9-]+")` | Adds a parameter regex constraint (`{*path}` wildcards add `.*` automatically). |

## `@routes` directive (`oxblade`)

With the default `blade` feature enabled, `@routes` supports positional and named arguments:

```blade
@routes
@routes('admin')
@routes(['guest', 'admin'])
@routes(null, 'nonce-abc123')
@routes(nonce: 'nonce-abc123')
@routes(group: ['guest', 'admin'], nonce: 'nonce-abc123')
@routes(json: true)
```

The first non-JSON `@routes` in a render emits `<script type="text/javascript">const Ziggy=...;[route()]</script>`. Subsequent non-JSON `@routes` calls in the same render (or shared `oxblade::engine::RenderState`) emit `<script type="text/javascript">Object.assign(Ziggy.routes,...);</script>`. `@routes(json: true)` emits `<script id="ziggy-routes-json" type="application/json">...</script>` without marking the script helper as rendered.

## `ziggy:generate` CLI flags

```shellscript
cargo run -- ziggy:generate [path] [OPTIONS]
```

| Flag | Default | Description |
| --- | --- | --- |
| `[path]` | `resources/js/ziggy.js` | Output JS file or directory (`dir` writes `dir/ziggy.js`). |
| `--types[=<path>]` | off | Also write TypeScript `RouteList` declarations (`<stem>.d.ts` or `<path>`). |
| `--types-only` | off | Write only the `.d.ts` file without writing the `.js` file. |
| `--realpath` | off | Treat output paths as absolute rather than relative to `base_path`. |
| `--url <URL>` | `APP_URL` | Override the exported base URL (absolute URL or relative pathname). |
| `--group <NAME>` | none | Export only the named route group from `JsRoutesConfig::groups`. |
| `--only <PATTERNS>` | none | Comma-separated wildcard patterns to include. |
| `--except <PATTERNS>` | none | Comma-separated wildcard patterns to exclude. |

## Custom output formatters

Attach `OutputFormatters` to `Config` (or `BladeRouteGenerator::with_formatters`) to override any of the five outputs (`script`, `merge_script`, `json`, `file`, `types`), mirroring PHP's `config('ziggy.output.*')`.

## Error variants

`laravel_rust_js_routes_core::Error` is `#[non_exhaustive]` with these variants:

- `Error::InvalidNonce { reason }`: a CSP nonce contained characters outside `[A-Za-z0-9+/=_-]` or exceeded 512 bytes.
- `Error::InvalidUrl { url, reason }`: a base URL or `--url` override was empty or contained control characters.
- `Error::InvalidPath { path, reason }`: a relative output path contained `..`, was empty, or included a drive prefix without `--realpath`.
- `Error::Io { path, source }`: creating directories or writing a generated file failed.
- `Error::Serialize(err)`: JSON serialization failed.
- `Error::Formatter(msg)`: a custom output formatter returned an error.
