#![cfg(feature = "blade")]
#![allow(missing_docs, clippy::unwrap_used, clippy::expect_used)]

use std::sync::Arc;

use laravel_rust_js_routes::{
    JsRoutesConfig, JsRoutesService, ROUTE_UMD_JS, RouteCollection, RouteDefinition, blade,
};
use oxblade::engine::{Environment, Limits, RenderBudget, RenderState, RequestContext};
use oxblade::error::ErrorKind;
use oxblade::loader::MemoryLoader;
use oxblade::value::ValueMap;

fn sample_service(skip_route_function: bool) -> Arc<JsRoutesService> {
    let routes = RouteCollection::new()
        .with_route(RouteDefinition::new("posts.index", "posts", ["GET"]))
        .with_route(RouteDefinition::new("posts.show", "posts/{post:slug}", ["GET"]))
        .with_route(RouteDefinition::new("admin.users.index", "admin/users", ["GET"]))
        .with_route(RouteDefinition::new("internal.debug", "_debug", ["GET"]));

    let config = JsRoutesConfig::new()
        .with_except(["internal.*"])
        .with_group("guest", ["posts.*"])
        .with_group("admin", ["admin.*"])
        .with_skip_route_function(skip_route_function);

    Arc::new(JsRoutesService::new(config, "https://example.test").with_routes(routes))
}

#[test]
fn routes_directive_renders_full_script_nonce_json_groups_and_merges() {
    let env = blade::register(
        Environment::builder(
            MemoryLoader::new()
                .view("full", "@routes")
                .view("nonce", "@routes(nonce: 'csp-nonce-1')")
                .view("group_single", "@routes('admin')")
                .view("group_empty_list", "@routes([])")
                .view("group_multi", "@routes(['guest', 'admin'], 'nonce-2')")
                .view("json", "@routes(json: true)")
                .view("repeated", "@routes('guest', 'n1')\n@routes('admin', 'n1')")
                .view("json_then_script", "@routes(json: true)\n@routes"),
        ),
        sample_service(false),
    )
    .unwrap()
    .build();

    let full = env.render("full", ValueMap::new()).unwrap();
    assert!(full.starts_with("<script type=\"text/javascript\">const Ziggy="));
    assert!(full.ends_with(&format!(";{ROUTE_UMD_JS}</script>")));
    assert!(full.contains("posts.index"));
    assert!(!full.contains("internal.debug"));

    let with_nonce = env.render("nonce", ValueMap::new()).unwrap();
    assert!(with_nonce.starts_with("<script type=\"text/javascript\" nonce=\"csp-nonce-1\">"));

    let admin_only = env.render("group_single", ValueMap::new()).unwrap();
    assert!(admin_only.contains("admin.users.index"));
    assert!(!admin_only.contains("posts.index"));

    let empty_group_list = env.render("group_empty_list", ValueMap::new()).unwrap();
    assert!(empty_group_list.contains("\"routes\":{}"));
    assert!(!empty_group_list.contains("posts.index"));
    assert!(!empty_group_list.contains("admin.users.index"));

    let multi = env.render("group_multi", ValueMap::new()).unwrap();
    assert!(multi.starts_with("<script type=\"text/javascript\" nonce=\"nonce-2\">"));
    assert!(multi.contains("posts.index"));
    assert!(multi.contains("admin.users.index"));

    let json = env.render("json", ValueMap::new()).unwrap();
    assert!(json.starts_with("<script id=\"ziggy-routes-json\" type=\"application/json\">"));
    assert!(json.ends_with("</script>"));
    assert!(!json.contains("const Ziggy="));

    let repeated = env.render("repeated", ValueMap::new()).unwrap();
    let (first_tag, second_tag) = repeated.split_once("</script>").unwrap();
    assert!(first_tag.starts_with("<script type=\"text/javascript\" nonce=\"n1\">const Ziggy="));
    assert!(
        second_tag.starts_with("<script type=\"text/javascript\" nonce=\"n1\">Object.assign(Ziggy.routes,")
    );
    assert!(second_tag.contains("admin.users.index"));
    assert!(second_tag.ends_with("</script>"));

    // JSON mode does not mark full script as generated.
    let json_then_script = env.render("json_then_script", ValueMap::new()).unwrap();
    let (json_part, script_part) = json_then_script.split_once("</script>").unwrap();
    assert!(json_part.contains("type=\"application/json\""));
    assert!(script_part.contains("const Ziggy="));
}

#[test]
fn routes_directive_isolates_separate_renders_and_shares_render_state() {
    let env = blade::register(
        Environment::builder(
            MemoryLoader::new()
                .view("one", "@routes('guest')")
                .view("two", "@routes('admin')"),
        ),
        sample_service(true),
    )
    .unwrap()
    .build();

    // Two independent renders both emit full `const Ziggy=...;` scripts (no cross-request leak).
    let first = env.render("one", ValueMap::new()).unwrap();
    let second = env.render("one", ValueMap::new()).unwrap();
    assert!(first.contains("const Ziggy="));
    assert!(second.contains("const Ziggy="));

    // Two views sharing one RenderState merge cleanly.
    let shared = RenderState::new();
    let req =
        RequestContext::default().with_budget(RenderBudget::new(Limits::default()).with_render_state(shared));
    let head = env.render_layers("one", [ValueMap::new()], &req, None).unwrap();
    let body = env.render_layers("two", [ValueMap::new()], &req, None).unwrap();
    assert!(head.contains("const Ziggy="));
    assert!(body.contains("Object.assign(Ziggy.routes,"));
}

#[test]
fn routes_directive_rejects_invalid_nonces_unknown_args_and_plain_text() {
    let env = blade::register(
        Environment::builder(
            MemoryLoader::new()
                .view("bad_nonce", "@routes(nonce: 'bad\" onload=\"x')")
                .view("unknown_arg", "@routes(foo: 'bar')")
                .view("bad_group_type", "@routes(123)")
                .view("plain", "@routes"),
        ),
        sample_service(true),
    )
    .unwrap()
    .build();

    for name in ["bad_nonce", "unknown_arg", "bad_group_type"] {
        let err = env.render(name, ValueMap::new()).unwrap_err();
        assert_eq!(err.kind, ErrorKind::Render, "expected render error for {name}");
    }

    let plain_env = blade::register(
        Environment::builder(MemoryLoader::new().view("plain", "@routes")).plain_text(true),
        sample_service(true),
    )
    .unwrap()
    .build();
    let err = plain_env.render("plain", ValueMap::new()).unwrap_err();
    assert_eq!(err.kind, ErrorKind::Render);
    assert!(err.message.contains("plain-text"));
}
