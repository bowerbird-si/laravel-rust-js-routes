#![no_main]

use laravel_rust_js_routes_core::{
    JsRoutes, JsRoutesConfig, RouteCollection, RouteDefinition, wildcard_match,
};
use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    let text = String::from_utf8_lossy(data);
    let mut lines = text.lines();
    let route_name = lines.next().unwrap_or("posts.show");
    let only_pat = lines.next().unwrap_or("posts.*");
    let except_pat = lines.next().unwrap_or("admin.*");

    let _ = wildcard_match(only_pat, route_name);
    let _ = wildcard_match(except_pat, route_name);

    let routes = RouteCollection::new()
        .with_route(RouteDefinition::new(route_name, "a", ["GET"]))
        .with_route(RouteDefinition::new("admin.secret", "admin/secret", ["GET"]));

    // Fail-closed invariant: when except includes admin.*, admin.secret must never appear even
    // when only is also configured.
    let cfg = JsRoutesConfig::new()
        .with_only([only_pat, "*"])
        .with_except([except_pat, "admin.*"]);
    if let Ok(exporter) = JsRoutes::new(&routes, cfg, "https://example.test") {
        let payload = exporter.to_payload();
        assert!(!payload.routes.contains_key("admin.secret"));
    }
});
