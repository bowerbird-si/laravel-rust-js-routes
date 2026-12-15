# Cookbook

End-to-end recipes for rendering `@routes` in `oxblade`, generating typed ES modules for Vite, serving route metadata from a JSON endpoint, and splitting public and admin route groups.

## Recipe 1: Embed `@routes` in `oxblade` with a CSP nonce

**Goal:** Render the `Ziggy` route object and inline `route()` helper in an `oxblade` layout under a strict Content Security Policy.

**Setup:** Keep the default `blade` feature enabled on `laravel-rust-js-routes` and register both `BladeServiceProvider` and `JsRoutesServiceProvider`.

```rust
use laravel::Application;
use laravel_rust_js_routes::{
    JsRoutesConfig, JsRoutesService, JsRoutesServiceProvider, RouteImportOptions,
};
use oxblade_laravel::{BladeEngine, BladeServiceProvider};

async fn list_posts() -> &'static str { "posts" }
async fn admin_users() -> &'static str { "admin" }

async fn boot_app() -> laravel::Result<Application> {
    let app = Application::configure()
        .with_providers(|providers| {
            providers.add(BladeServiceProvider::new(|_| BladeEngine::new()));
            providers.add(JsRoutesServiceProvider::new());
        })
        .with_config(|config, _| {
            config.app.url = "https://example.test".to_owned();
            config.set(JsRoutesConfig::new().with_except(["admin.*"]));
            config.set(
                RouteImportOptions::new()
                    .name(list_posts, "posts.index")
                    .name(admin_users, "admin.users"),
            );
        })
        .with_routing(|routing, _| {
            routing.routes(|router| {
                router.get("/posts", list_posts);
                router.get("/admin/users", admin_users);
                router.get("/", || async { laravel::view::view("layout", ()) });
            });
        })
        .create();

    app.boot().await?;
    let service = app.scope(async || laravel::resolve::<JsRoutesService>().await).await?;
    service.load_route_table(app.routes());
    Ok(app)
}
```

In `resources/views/layout.blade.html`:

```blade
<!doctype html>
<html>
  <head>
    @routes(nonce: $csp_nonce)
  </head>
  <body>
    <script nonce="{{ $csp_nonce }}">
      const url = route('posts.index');
    </script>
  </body>
</html>
```

**How it works and pitfalls:** Pass a fresh, cryptographically random base64 nonce per response matching your `Content-Security-Policy: script-src 'nonce-...'` header. Nonces with characters outside `[A-Za-z0-9+/=_-]` return a render error instead of writing unescaped HTML.

## Recipe 2: Generate ES modules and TypeScript types for Vite

**Goal:** Write `resources/js/ziggy.js` and `resources/js/ziggy.d.ts` during frontend builds so TypeScript checks route names and parameters.

**Setup:** Register `JsRoutesServiceProvider` in your Laravel for Rust application.

```shellscript
cargo run -- ziggy:generate --types --url https://example.test
```

Import the generated routes alongside `ziggy-js` in TypeScript:

```typescript
import { route } from 'ziggy-js';
import { Ziggy } from './ziggy';

const showUrl = route('posts.show', { post: 'hello-world' }, true, Ziggy);
```

**How it works and pitfalls:** Pass `--types-only` if you render `@routes` in HTML and only need IDE autocomplete from `.d.ts`. Relative paths reject `..` segments; pass `--realpath` only when writing intentionally to an absolute path outside the project root.

## Recipe 3: Serve route definitions from an API endpoint

**Goal:** Expose filtered routes as JSON for a standalone SPA.

**Setup:** Add a route that resolves `JsRoutesService` and calls `routes_json_response`.

```rust
use laravel::http::Response;
use laravel_rust_js_routes::{JsRoutesService, routes_json_response};

pub async fn ziggy_json() -> laravel::Result<Response> {
    let service = laravel::resolve::<JsRoutesService>().await?;
    let exporter = service
        .exporter(None)
        .map_err(|err| std::io::Error::other(err.to_string()))?;
    routes_json_response(&exporter)
        .map_err(|err| std::io::Error::other(err.to_string()).into())
}
```

**How it works and pitfalls:** `service.exporter(None)` uses the current request's origin (`laravel::url::to("/")`), so subdomain and port values follow the active request.

## Recipe 4: Split public and admin route groups

**Goal:** Keep internal routes globally excluded while exposing distinct `public` and `admin` route groups to separate layouts.

```rust
use laravel_rust_js_routes::JsRoutesConfig;

fn routes_config() -> JsRoutesConfig {
    JsRoutesConfig::new()
        .with_except(["internal.*", "_debugbar.*"])
        .with_group("public", ["home", "posts.*"])
        .with_group("admin", ["admin.*"])
}
```

In your base layout, render `@routes('public', $nonce)`. In an admin child view within the same render, add `@routes('admin', $nonce)`: the second directive emits `<script type="text/javascript" nonce="...">Object.assign(Ziggy.routes,{...});</script>` rather than duplicating the `route()` helper, while `internal.*` and `_debugbar.*` remain excluded across every group.
