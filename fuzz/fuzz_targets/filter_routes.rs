#![no_main]

use laravel_rust_js_routes_core::{
    GroupSelection, JsRoutes, JsRoutesConfig, RouteCollection, RouteDefinition, wildcard_match,
};
use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    let text = String::from_utf8_lossy(data);
    let mut lines = text.lines();
    let route_name = lines.next().unwrap_or("posts.show");
    let only_pat = lines.next().unwrap_or("posts.*");
    let except_pat = lines.next().unwrap_or("admin.*");
    let group_name = lines.next().unwrap_or("public");

    let _ = wildcard_match(only_pat, route_name);
    let _ = wildcard_match(except_pat, route_name);

    let routes = RouteCollection::new()
        .with_route(RouteDefinition::new(route_name, "a", ["GET"]))
        .with_route(RouteDefinition::new("admin.secret", "admin/secret", ["GET"]))
        .with_route(RouteDefinition::new("posts.index", "posts", ["GET"]));

    // 1. Global except holds even with conflicting only, mixed ! patterns, and group selection.
    let cfg = JsRoutesConfig::new()
        .with_only([only_pat, "*"])
        .with_except(["!admin.*", except_pat])
        .with_group("public", ["*"])
        .with_group(group_name, ["*"]);

    let exporter = JsRoutes::new(&routes, cfg.clone(), "https://example.test").expect("valid");
    assert!(!exporter.to_payload().routes.contains_key("admin.secret"));

    // 2. Selecting any group (valid, empty, or guaranteed-unconfigured) never leaks admin.secret.
    let unconfigured = if group_name == "unknown-group" {
        "never-configured-group"
    } else {
        "unknown-group"
    };
    for sel in [
        GroupSelection::Single(group_name.to_owned()),
        GroupSelection::Single(String::new()),
        GroupSelection::Many(Vec::new()),
        GroupSelection::Many(vec!["public".to_owned(), unconfigured.to_owned()]),
    ] {
        let grouped = JsRoutes::new(&routes, cfg.clone(), "https://example.test")
            .expect("valid")
            .with_group(sel.clone())
            .to_payload();
        assert!(!grouped.routes.contains_key("admin.secret"));
        if matches!(sel, GroupSelection::Single(ref s) if s.is_empty())
            || matches!(sel, GroupSelection::Many(ref v) if v.is_empty() || v.iter().any(|g| g == unconfigured))
        {
            assert!(grouped.routes.is_empty());
        }
    }
});
