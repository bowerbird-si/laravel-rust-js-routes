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
- **Closures and views:** Anonymous closures (`{{closure}}`), `view ...`, `redirect ...`, and built-in framework handler prefixes (`laravel::workflow::`, `laravel::broadcast::`, `laravel::routing::`, `laravel_workflow::`, `laravel_http::`, `laravel_core::`, `laravel_broadcast::`) are skipped unless explicitly aliased.

## Deliberate differences from PHP

Each item below corresponds to a `diverged` row in `parity.toml`:

1. **JSON serialization (`payload.to_json`):** `to_json()` writes compact UTF-8 JSON (use `to_script_json()` for HTML script contexts), and an empty `routes` map always serializes as `{}`.
2. **Global filters, mixed exclusions, and groups (`filter.except`, `filter.groups_single`, `filter.groups_multiple`, `filter.only_and_except_conflict`):** Both `only` and `except` apply together when configured, exclusion mode strips one leading `!` from each entry consistently, and global `only`/`except` filters remain enforced even when a named group is selected.
3. **Unconfigured or empty groups and empty `only` (`filter.unconfigured_group`):** Requesting an unconfigured group name, an empty group list, an empty group name, or setting an empty `only` list exports an empty route map.
4. **HTML `<script>` escaping, own-property merges, and CSP nonce validation (`blade.script_escaping`):** Built-in renderers escape `<`, `>`, `&`, U+2028, and U+2029 in embedded JSON, preserve own-property semantics for `__proto__` keys at any depth via `JSON.parse` and own-property-safe merges (`Object.defineProperties` / `Object.defineProperty`), and require CSP nonces matching `[A-Za-z0-9+/=_-]` (up to 512 bytes) or fail with `Error::InvalidNonce`.
5. **Route model binding keys (`payload.implicit_eloquent_bindings`):** Scoped `{param:field}` URI bindings (such as `/posts/{post:slug}`) are extracted automatically. Declare any additional parameter binding keys explicitly with `RouteImportOptions::with_binding` or `RouteDefinition::with_binding`.
6. **Laravel Folio (`payload.folio_routes`):** Laravel Folio is PHP-only and is not present in Laravel for Rust.
7. **Empty TypeScript `RouteList` (`command.generate_types`):** When zero routes are exported, `ziggy:generate --types` writes valid TypeScript `interface RouteList {}`.
8. **Route cache invalidation (`payload.cache_clear`):** `RouteCache` keys hits by `(collection_id, middleware_filter)` and refreshes collection identity on `RouteCollection::clone`, `push`, and `extend`, so mutated collections never return stale routes (and `RouteCache::clear()` / `JsRoutesService::clear_routes()` remain available).
9. **Per-render state:** `BladeRouteGenerator` is instantiated per render/request and the `oxblade` directive uses `oxblade`'s per-render `@once` store.
