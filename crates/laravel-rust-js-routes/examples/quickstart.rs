//! Minimal runnable quick start for `laravel-rust-js-routes`.

use laravel::Application;
use laravel_rust_js_routes::{
    BladeOptions, BladeRouteGenerator, JsRoutes, JsRoutesConfig, RouteImportOptions, from_route_table,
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
    println!("Rendered {} bytes of <script> output.", html.len());
    Ok(())
}
