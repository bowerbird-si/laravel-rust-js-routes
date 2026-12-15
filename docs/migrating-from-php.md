# Migrating from PHP

Map `tightenco/ziggy` configuration, Blade directives, Artisan commands, and deliberate behaviour differences when moving from PHP to `laravel-rust-js-routes`.

## PHP to Rust mapping

| `tightenco/ziggy` (PHP) | `laravel-rust-js-routes` (Rust) |
| --- | --- |
| `new Ziggy($group, $url)` | `JsRoutes::new(&routes, config, url)?.with_group(group)` |
| `Ziggy::clearRoutes()` | `RouteCache::clear()` / `JsRoutesService::clear_routes()` |
| `(new Ziggy)->toJson()` | `exporter.to_json()?` |
| `response()->json(new Ziggy)` | `routes_json_response(&exporter)?` |
| `config('ziggy.only')` / `ziggy.except` | `JsRoutesConfig::with_only` / `with_except` |
| `config('ziggy.groups')` | `JsRoutesConfig::with_group(name, patterns)` |
| `config('ziggy.middleware')` | `JsRoutesConfig::with_middleware(MiddlewareFilter::All \| Only(...))` |
| `config('ziggy.skip-route-function')` | `JsRoutesConfig::with_skip_route_function(true)` |
| `config('ziggy.output.*')` | `OutputFormatters::with_{script,merge_script,json,file,types}` |
| `(new BladeRouteGenerator)->generate(...)` | `BladeRouteGenerator::new(exporter).generate(&BladeOptions::new()...)` |
| `@routes`, `@routes('admin')`, `@routes(nonce: '...', json: true)` | Same `@routes` directive syntax in `oxblade` |
| `php artisan ziggy:generate` | `cargo run -- ziggy:generate` |

## Route naming in Laravel for Rust

PHP routes call `->name('posts.show')`. Laravel for Rust identifies routes by their handler function (`RouteInfo::handler`) instead.

- **Automatic naming (default):** `my_app::handlers::posts::show` with `.strip_prefix("my_app::handlers::")` becomes `posts.show`.
- **Explicit naming:** Call `RouteImportOptions::new().name(posts::show, "posts.show")` for compile-checked names that survive handler refactors.
- **Closures and views:** Anonymous closures (`{{closure}}`), `view ...`, `redirect ...`, and internal `laravel::` routes are skipped unless explicitly aliased.

## Deliberate differences from PHP

Each item below corresponds to a `diverged` row in `parity.toml`:

1. **Both `only` and `except` set together (`filter.only_and_except_conflict`):** Both filters apply together: a route must match `only` and must not match `except`. This applies to `JsRoutesConfig` and to `ziggy:generate --only ... --except ...`.
2. **Unconfigured groups and empty `only` (`filter.unconfigured_group`):** Requesting a group name that does not exist in `JsRoutesConfig::groups`, or setting an empty `only` list, exports an empty route map instead of all routes.
3. **HTML `<script>` escaping and CSP nonce validation (`blade.script_escaping`):** JSON embedded in `<script>` elements and `.js` files escapes `<`, `>`, `&`, U+2028, and U+2029. Nonce values must match `[A-Za-z0-9+/=._-]` (up to 512 bytes) or fail with `Error::InvalidNonce`.
4. **Route model binding keys (`payload.implicit_eloquent_bindings`):** Scoped `{param:field}` URI bindings (such as `/posts/{post:slug}`) are extracted automatically. Because Rust has no runtime reflection over PHP Eloquent models, declare any additional parameter binding keys explicitly with `RouteImportOptions::with_binding` or `RouteDefinition::with_binding`.
5. **Laravel Folio (`payload.folio_routes`):** Laravel Folio is PHP-only and is not present in Laravel for Rust.
6. **Per-render state instead of a global static:** `BladeRouteGenerator` is instantiated per render/request and the `oxblade` directive uses `oxblade`'s per-render `@once` store, avoiding cross-request races in multi-threaded Rust servers.
7. **Empty TypeScript `RouteList`:** When zero routes are exported, `ziggy:generate --types` writes valid TypeScript `interface RouteList {}`.
