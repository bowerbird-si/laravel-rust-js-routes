#![no_main]

use std::sync::Arc;

use laravel_rust_js_routes::{
    JsRoutesConfig, JsRoutesService, RouteCollection, RouteDefinition, blade,
};
use libfuzzer_sys::fuzz_target;
use oxblade::engine::Environment;
use oxblade::loader::MemoryLoader;
use oxblade::value::{Value, ValueMap};

fuzz_target!(|data: &[u8]| {
    let text = String::from_utf8_lossy(data);
    let mut lines = text.splitn(3, '\n');
    let group_str = lines.next().unwrap_or("");
    let nonce_str = lines.next().unwrap_or("");
    let json_flag = lines.next().is_some_and(|s| s.starts_with('1'));

    let routes = RouteCollection::new()
        .with_route(RouteDefinition::new("posts.index", "posts", ["GET"]))
        .with_route(RouteDefinition::new("admin.secret", "admin/secret", ["GET"]));
    let config = JsRoutesConfig::new()
        .with_except(["admin.*"])
        .with_group("public", ["posts.*"]);
    let service =
        Arc::new(JsRoutesService::new(config, "https://example.test").with_routes(routes));

    let env = blade::register(
        Environment::builder(
            MemoryLoader::new()
                .view("t1", "@routes(group_val, nonce_val, json_val)")
                .view("t2", "@routes(group: group_list, nonce: nonce_val)"),
        ),
        service,
    )
    .expect("directive registers")
    .build();

    let mut vars = ValueMap::new();
    vars.insert("group_val".into(), Value::string(group_str));
    vars.insert("nonce_val".into(), Value::string(nonce_str));
    vars.insert("json_val".into(), Value::Bool(json_flag));
    vars.insert(
        "group_list".into(),
        Value::List(vec![Value::string(group_str)]),
    );

    for view in ["t1", "t2"] {
        if let Ok(html) = env.render(view, vars.clone()) {
            assert!(!html.contains("admin.secret"));
            if let Some(inner) = html
                .split_once('>')
                .map(|(_, s)| s)
                .and_then(|s| s.strip_suffix("</script>"))
            {
                assert!(!inner.to_ascii_lowercase().contains("</script"));
                assert!(!inner.contains("<!--"));
                assert!(!inner.contains('\u{2028}'));
                assert!(!inner.contains('\u{2029}'));
            }
        }
    }
});
