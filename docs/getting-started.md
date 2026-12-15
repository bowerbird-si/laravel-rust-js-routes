# Getting started

Install `laravel-rust-js-routes`, import routes from your Laravel for Rust route table, and render script-safe `<script>` output or generated JavaScript files.

## Prerequisites

- Rust 1.99 or newer (edition 2024).
- Laravel for Rust `0.3` (optional if you use the framework-free `laravel-rust-js-routes-core` crate).

## Installation

Add the crate from Git before the first crates.io release:

```shellscript
cargo add --git https://github.com/bowerbird-si/laravel-rust-js-routes laravel-rust-js-routes
```

If you do not use `oxblade` and only want the Laravel route importer and `ziggy:generate` command, disable default features:

```shellscript
cargo add --git https://github.com/bowerbird-si/laravel-rust-js-routes laravel-rust-js-routes --no-default-features
```

For a framework-free Rust service or build tool, add the core crate directly:

```shellscript
cargo add --git https://github.com/bowerbird-si/laravel-rust-js-routes laravel-rust-js-routes-core
```

## Minimal example

Import routes from `app.routes()`, exclude admin routes, and render a `<script>` tag with a CSP nonce and the bundled `ziggy-js` `route()` helper:

```rust
use laravel::Application;
use laravel_rust_js_routes::{
    BladeOptions, BladeRouteGenerator, JsRoutes, JsRoutesConfig, RouteImportOptions,
    from_route_table,
};

async fn list_posts() -> &'static str {
    "posts"
}

async fn show_post() -> &'static str {
    "post"
}

async fn admin_users() -> &'static str {
    "admin"
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let app = Application::configure()
        .for_testing(env!("CARGO_MANIFEST_DIR"))
        .with_routing(|routing, _| {
            routing.routes(|router| {
                router.get("/posts", list_posts);
                router.get("/posts/{post:slug}", show_post);
                router.get("/admin/users", admin_users);
            });
        })
        .create();

    let import = RouteImportOptions::new()
        .name(list_posts, "posts.index")
        .name(show_post, "posts.show")
        .name(admin_users, "admin.users.index");
    let routes = from_route_table(app.routes(), &import);

    let config = JsRoutesConfig::new().with_except(["admin.*"]);
    let exporter = JsRoutes::new(&routes, config, "https://example.test")?;

    let mut blade = BladeRouteGenerator::new(exporter);
    let html = blade.generate(&BladeOptions::new().with_nonce("nonce-example"))?;
    assert!(html.contains("posts.show"));
    assert!(!html.contains("admin.users.index"));
    Ok(())
}
```

## Laravel service provider setup

Register `JsRoutesServiceProvider` alongside `BladeServiceProvider` to enable the `@routes` directive and the `ziggy:generate` command:

```rust
use laravel::Application;
use laravel_rust_js_routes::{
    JsRoutesConfig, JsRoutesServiceProvider, RouteImportOptions,
};
use oxblade_laravel::{BladeEngine, BladeServiceProvider};

fn configure_app() -> Application {
    Application::configure()
        .with_providers(|providers| {
            providers.add(BladeServiceProvider::new(|_| BladeEngine::new()));
            providers.add(JsRoutesServiceProvider::new());
        })
        .with_config(|config, _| {
            config.set(JsRoutesConfig::new().with_except(["admin.*"]));
            config.set(RouteImportOptions::new().strip_prefix("my_app::handlers::"));
        })
        .create()
}
```

After `app.boot().await`, load the route table into the container service once (`svc.load_route_table(app.routes())`) so `@routes` and API handlers serve your live routes. The `ziggy:generate` console command reads `app.routes()` directly.

## Next

- [Configuration and reference](configuration.md) for filtering, CLI flags, and custom formatters.
- [Cookbook](cookbook.md) for complete `oxblade`, TypeScript, and JSON API recipes.
- [Security](security.md) for `<script>` escaping, CSP nonces, and filter boundaries.
