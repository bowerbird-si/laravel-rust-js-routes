#![allow(missing_docs, clippy::unwrap_used, clippy::expect_used)]

use laravel_rust_js_routes_core::{
    BladeOptions, BladeRouteGenerator, Error, GenerateOptions, INDEX_D_TS, INDEX_JS, JsRoutes,
    JsRoutesConfig, MiddlewareFilter, OutputFormatters, PROVENANCE_JSON, ROUTE_UMD_JS, RouteCache,
    RouteCollection, RouteDefinition, ZIGGY_JS_COMMIT, ZIGGY_JS_VERSION, escape_script_json, generate_files,
    render_file, render_json_tag, render_merge_script, render_script, validate_nonce,
};
use serde_json::Value;

#[test]
fn script_outputs_escape_script_close_html_comments_and_unicode_line_terminators() {
    let evil_route = RouteDefinition::new(
        "evil</script><script>alert(1)</script>",
        "posts/{post}/\u{2028}/\u{2029}/<!--comment-->",
        ["GET"],
    )
    .with_domain("sub.<script>.example.test")
    .with_where("post", "</script>&<>");

    let routes = RouteCollection::new().with_route(evil_route);
    let exporter = JsRoutes::new(&routes, JsRoutesConfig::new(), "https://example.test")
        .unwrap()
        .with_default("x", "</script>\u{2028}\u{2029}<!--");
    let payload = exporter.to_payload();

    let script = render_script(&payload, true, Some("validNonce+1/2="), None).unwrap();
    let merge = render_merge_script(&payload, Some("validNonce+1/2="), None).unwrap();
    let json_tag = render_json_tag(&payload, None).unwrap();
    let file_js = render_file(&payload, None).unwrap();

    for (label, output) in [
        ("script", &script),
        ("merge", &merge),
        ("json_tag", &json_tag),
        ("file_js", &file_js),
    ] {
        // Outside the single outer <script ...>...</script> wrapper, no raw breakout sequences may appear.
        let inner = output
            .strip_prefix("<script")
            .and_then(|s| s.split_once('>').map(|(_, rest)| rest))
            .and_then(|s| s.strip_suffix("</script>"))
            .unwrap_or(output.as_str());

        assert!(
            !inner.to_ascii_lowercase().contains("</script"),
            "{label} contained raw </script"
        );
        assert!(!inner.contains("<!--"), "{label} contained raw <!--");
        assert!(!inner.contains('\u{2028}'), "{label} contained raw U+2028");
        assert!(!inner.contains('\u{2029}'), "{label} contained raw U+2029");
    }

    // Escaped JSON still decodes back to the exact original values.
    let escaped = escape_script_json(&payload.to_json().unwrap());
    assert!(!escaped.contains('<'));
    assert!(!escaped.contains('>'));
    assert!(!escaped.contains('&'));
    assert!(!escaped.contains('\u{2028}'));
    assert!(!escaped.contains('\u{2029}'));
    let roundtrip: Value = serde_json::from_str(&escaped).unwrap();
    assert_eq!(
        roundtrip["defaults"]["x"].as_str().unwrap(),
        "</script>\u{2028}\u{2029}<!--"
    );
}

#[test]
fn csp_nonce_rejects_attribute_breakout_and_control_characters() {
    for good in ["nonce-abc123", "rAnd0m+/Base64==", "a_b-c_d", "0123456789abcdef"] {
        assert_eq!(validate_nonce(Some(good)).unwrap(), Some(good));
    }
    assert_eq!(validate_nonce(None).unwrap(), None);
    assert_eq!(validate_nonce(Some("")).unwrap(), None);

    for bad in [
        "abc\" onload=\"alert(1)",
        "abc' onload='alert(1)",
        "abc><script>alert(1)</script>",
        "abc def",
        "abc\ndef",
        "abc\rdef",
        "abc\0def",
        "abc\\def",
        "abc&quot;",
        "abc.def",
        "abc\u{0085}def",
        "abc\u{00A0}def",
        "abc\u{2028}def",
        &"a".repeat(513),
    ] {
        let err = validate_nonce(Some(bad)).unwrap_err();
        assert!(
            matches!(err, Error::InvalidNonce { .. }),
            "expected InvalidNonce for {bad:?}, got {err:?}"
        );
    }

    // Verify BladeRouteGenerator surfaces InvalidNonce instead of emitting unescaped HTML.
    let routes = RouteCollection::new().with_route(RouteDefinition::new("home", "home", ["GET"]));
    let exporter = JsRoutes::new(&routes, JsRoutesConfig::new(), "https://example.test").unwrap();
    let mut blade = BladeRouteGenerator::new(exporter);
    let err = blade
        .generate(&BladeOptions::new().with_nonce("x\" onclick=\"alert(1)"))
        .unwrap_err();
    assert!(matches!(err, Error::InvalidNonce { .. }));
    // Failed call must not mark the generator as already generated.
    assert!(!blade.is_generated());
}

#[test]
fn route_filtering_fails_closed_and_never_leaks_excluded_routes() {
    let routes = RouteCollection::new()
        .with_route(RouteDefinition::new("home", "home", ["GET"]))
        .with_route(RouteDefinition::new("posts.index", "posts", ["GET"]))
        .with_route(RouteDefinition::new("admin.users", "admin/users", ["GET"]))
        .with_route(RouteDefinition::new("internal.metrics", "metrics", ["GET"]));

    // 1. Both only and except set in config -> both apply, admin.* never leaks.
    let cfg = JsRoutesConfig::new()
        .with_only(["home", "admin.*"])
        .with_except(["admin.*"]);
    let payload = JsRoutes::new(&routes, cfg, "https://example.test")
        .unwrap()
        .to_payload();
    assert_eq!(payload.routes.keys().cloned().collect::<Vec<_>>(), vec!["home"]);

    // 2. Empty only list -> empty routes (never leaks all routes).
    let cfg = JsRoutesConfig::new().with_only(Vec::<String>::new());
    let payload = JsRoutes::new(&routes, cfg, "https://example.test")
        .unwrap()
        .to_payload();
    assert!(payload.routes.is_empty());

    // 3. Unconfigured single or multiple group -> empty routes (never leaks excluded routes).
    let cfg = JsRoutesConfig::new()
        .with_except(["admin.*", "internal.*"])
        .with_group("public", ["home"]);
    let single = JsRoutes::new(&routes, cfg.clone(), "https://example.test")
        .unwrap()
        .with_group("typo")
        .to_payload();
    assert!(single.routes.is_empty());

    let multi = JsRoutes::new(&routes, cfg.clone(), "https://example.test")
        .unwrap()
        .with_group(["typo1", "typo2"])
        .to_payload();
    assert!(multi.routes.is_empty());

    let empty_list = JsRoutes::new(&routes, cfg.clone(), "https://example.test")
        .unwrap()
        .with_group(Vec::<String>::new())
        .to_payload();
    assert!(empty_list.routes.is_empty());

    let empty_single = JsRoutes::new(&routes, cfg.clone(), "https://example.test")
        .unwrap()
        .with_group("")
        .to_payload();
    assert!(empty_single.routes.is_empty());

    // Mixed known + unknown group fails closed (never silently drops unknown group).
    let mixed_unknown = JsRoutes::new(&routes, cfg.clone(), "https://example.test")
        .unwrap()
        .with_group(["public", "typo"])
        .to_payload();
    assert!(mixed_unknown.routes.is_empty());

    // Global `except` cannot be bypassed by a configured group, and an explicit "" group key is rejected.
    let cfg_override_attempt = JsRoutesConfig::new()
        .with_except(["admin.*", "internal.*"])
        .with_group("all", ["*"])
        .with_group("", ["*"]);
    let grouped = JsRoutes::new(&routes, cfg_override_attempt.clone(), "https://example.test")
        .unwrap()
        .with_group("all")
        .to_payload();
    assert_eq!(
        grouped.routes.keys().cloned().collect::<Vec<_>>(),
        vec!["home", "posts.index"]
    );
    let empty_key_group = JsRoutes::new(&routes, cfg_override_attempt, "https://example.test")
        .unwrap()
        .with_group("")
        .to_payload();
    assert!(empty_key_group.routes.is_empty());

    // Mixed `!` patterns in `except` never drop an exclusion when another exclusion is added.
    let neg_only = JsRoutesConfig::new().with_except(["!admin.*"]);
    let neg_and_plain = JsRoutesConfig::new().with_except(["!admin.*", "internal.*"]);
    let p1 = JsRoutes::new(&routes, neg_only, "https://example.test")
        .unwrap()
        .to_payload();
    let p2 = JsRoutes::new(&routes, neg_and_plain, "https://example.test")
        .unwrap()
        .to_payload();
    assert!(!p1.routes.contains_key("admin.users"));
    assert!(!p2.routes.contains_key("admin.users"));
    assert!(!p2.routes.contains_key("internal.metrics"));

    // 4. Direct filter([], true) -> empty routes.
    let mut direct = JsRoutes::new(&routes, JsRoutesConfig::new(), "https://example.test").unwrap();
    direct.filter(Vec::<String>::new(), true);
    assert!(direct.to_payload().routes.is_empty());

    // 5. CLI both --only and --except -> both apply, admin.users never leaks.
    let temp = tempfile::tempdir().unwrap();
    let base = JsRoutes::new(&routes, JsRoutesConfig::new(), "https://example.test").unwrap();
    let written = generate_files(
        &base,
        temp.path(),
        &GenerateOptions::new()
            .with_only(["home", "admin.*"])
            .with_except(["admin.*"]),
        None,
    )
    .unwrap();
    let js = std::fs::read_to_string(written.js_path.unwrap()).unwrap();
    assert!(js.contains("\"home\""));
    assert!(!js.contains("admin.users"));
    assert!(!js.contains("internal.metrics"));
}

#[test]
fn relative_output_path_rejects_parent_traversal() {
    let temp = tempfile::tempdir().unwrap();
    let routes = RouteCollection::new().with_route(RouteDefinition::new("home", "home", ["GET"]));
    let base = JsRoutes::new(&routes, JsRoutesConfig::new(), "https://example.test").unwrap();

    let err = generate_files(
        &base,
        temp.path(),
        &GenerateOptions::new().with_path("../escape.js"),
        None,
    )
    .unwrap_err();
    assert!(matches!(err, Error::InvalidPath { .. }));

    let err_types = generate_files(
        &base,
        temp.path(),
        &GenerateOptions::new()
            .with_types_only(true)
            .with_types_path("../../escape.d.ts"),
        None,
    )
    .unwrap_err();
    assert!(matches!(err_types, Error::InvalidPath { .. }));
}

#[test]
fn shipped_ziggy_js_assets_match_provenance_and_are_script_safe() {
    let prov: Value = serde_json::from_str(PROVENANCE_JSON).unwrap();
    assert_eq!(prov["version"].as_str().unwrap(), ZIGGY_JS_VERSION);
    assert_eq!(prov["commit"].as_str().unwrap(), ZIGGY_JS_COMMIT);
    assert_eq!(prov["license"].as_str().unwrap(), "MIT");
    assert!(!ROUTE_UMD_JS.is_empty());
    assert!(!INDEX_JS.is_empty());
    assert!(!INDEX_D_TS.is_empty());
    assert!(!ROUTE_UMD_JS.to_ascii_lowercase().contains("</script"));
    assert!(!ROUTE_UMD_JS.contains('\u{2028}'));
    assert!(!ROUTE_UMD_JS.contains('\u{2029}'));
}

#[test]
fn blade_generator_preserves_base_exporter_group_when_options_omit_group() {
    let routes = RouteCollection::new()
        .with_route(RouteDefinition::new("home", "home", ["GET"]))
        .with_route(RouteDefinition::new("admin.users", "admin/users", ["GET"]));
    let cfg = JsRoutesConfig::new()
        .with_group("public", ["home"])
        .with_group("admin", ["admin.*"]);

    let exporter = JsRoutes::new(&routes, cfg, "https://example.test")
        .unwrap()
        .with_group("public");
    let mut blade = BladeRouteGenerator::new(exporter);

    let json_html = blade.generate(&BladeOptions::new().with_json(true)).unwrap();
    assert!(json_html.contains("\"home\""));
    assert!(!json_html.contains("admin.users"));

    let script_html = blade.generate(&BladeOptions::new()).unwrap();
    assert!(script_html.contains("\"home\""));
    assert!(!script_html.contains("admin.users"));
}

#[test]
fn route_cache_is_scoped_to_collection_and_middleware_policy() {
    let cache = RouteCache::new();
    let routes_a = RouteCollection::new()
        .with_route(RouteDefinition::new("secret.a", "secret-a", ["GET"]).with_middleware(["auth", "admin"]));
    let routes_b = RouteCollection::new().with_route(RouteDefinition::new("public.b", "b", ["GET"]));

    let p_a_all = JsRoutes::with_cache(
        &routes_a,
        &cache,
        JsRoutesConfig::new().with_middleware(MiddlewareFilter::All),
        "https://example.test",
    )
    .unwrap()
    .to_payload();
    assert_eq!(p_a_all.routes["secret.a"].middleware, vec!["auth", "admin"]);

    let p_a_none = JsRoutes::with_cache(
        &routes_a,
        &cache,
        JsRoutesConfig::new().with_middleware(MiddlewareFilter::None),
        "https://example.test",
    )
    .unwrap()
    .to_payload();
    assert!(p_a_none.routes["secret.a"].middleware.is_empty());

    let p_b = JsRoutes::with_cache(&routes_b, &cache, JsRoutesConfig::new(), "https://example.test")
        .unwrap()
        .to_payload();
    assert!(!p_b.routes.contains_key("secret.a"));
    assert!(p_b.routes.contains_key("public.b"));
}

#[test]
fn proto_route_name_preserves_own_enumerable_key_in_js_outputs() {
    let routes = RouteCollection::new()
        .with_route(RouteDefinition::new("__proto__", "proto-path", ["GET"]))
        .with_route(RouteDefinition::new("home", "home", ["GET"]));
    let payload = JsRoutes::new(&routes, JsRoutesConfig::new(), "https://example.test")
        .unwrap()
        .with_default("page", 2)
        .with_default("active", true)
        .to_payload();

    assert_eq!(payload.defaults["page"], serde_json::json!(2));
    assert_eq!(payload.defaults["active"], serde_json::json!(true));

    let script = render_script(&payload, false, None, None).unwrap();
    let merge = render_merge_script(&payload, None, None).unwrap();
    let file = render_file(&payload, None).unwrap();

    assert!(script.contains("const Ziggy=JSON.parse("));
    assert!(
        merge.contains("Object.defineProperties(Ziggy.routes,Object.getOwnPropertyDescriptors(JSON.parse(")
    );
    assert!(file.contains("const Ziggy = JSON.parse("));
    assert!(file.contains("Object.defineProperty(Ziggy.routes, k,"));

    // Ordinary local routes still merge browser-side `__proto__` routes as own enumerable keys,
    // and nested `__proto__` keys inside JSON defaults also use `JSON.parse(...)`.
    let ordinary_routes = RouteCollection::new().with_route(RouteDefinition::new("home", "home", ["GET"]));
    let nested_default_payload =
        JsRoutes::new(&ordinary_routes, JsRoutesConfig::new(), "https://example.test")
            .unwrap()
            .with_default(
                "nested",
                serde_json::from_str::<serde_json::Value>(r#"{"__proto__":{"polluted":1},"ok":true}"#)
                    .unwrap(),
            )
            .to_payload();
    let nested_script = render_script(&nested_default_payload, false, None, None).unwrap();
    assert!(nested_script.contains("const Ziggy=JSON.parse("));
    let ordinary_file = render_file(
        &JsRoutes::new(&ordinary_routes, JsRoutesConfig::new(), "https://example.test")
            .unwrap()
            .to_payload(),
        None,
    )
    .unwrap();
    assert!(ordinary_file.contains("Object.defineProperty(Ziggy.routes, k,"));

    if let Ok(output) = std::process::Command::new("node")
        .arg("-e")
        .arg(format!(
            "{script_body}\n{merge_body}\nif (!Object.prototype.hasOwnProperty.call(Ziggy.routes, '__proto__')) process.exit(2);\nif (Object.getPrototypeOf(Ziggy.routes) !== Object.prototype) process.exit(3);\nif (Ziggy.routes['__proto__'].uri !== 'proto-path') process.exit(4);\nif (Ziggy.defaults.page !== 2 || Ziggy.defaults.active !== true) process.exit(5);\n{{\n  const window = {{ Ziggy: {{ routes: JSON.parse('{{\"__proto__\":{{\"uri\":\"browser-proto\",\"methods\":[\"GET\"]}}}}') }} }};\n  {ordinary_file_body}\n  if (!Object.prototype.hasOwnProperty.call(Ziggy.routes, '__proto__')) process.exit(6);\n  if (Object.getPrototypeOf(Ziggy.routes) !== Object.prototype) process.exit(7);\n  if (Ziggy.routes['__proto__'].uri !== 'browser-proto') process.exit(8);\n}}\n{{\n  {nested_script_body}\n  if (!Object.prototype.hasOwnProperty.call(Ziggy.defaults.nested, '__proto__')) process.exit(9);\n  if (Object.getPrototypeOf(Ziggy.defaults.nested) !== Object.prototype) process.exit(10);\n}}",
            script_body = script
                .strip_prefix("<script type=\"text/javascript\">")
                .unwrap()
                .strip_suffix("</script>")
                .unwrap(),
            merge_body = merge
                .strip_prefix("<script type=\"text/javascript\">")
                .unwrap()
                .strip_suffix("</script>")
                .unwrap(),
            ordinary_file_body = ordinary_file.replace("export { Ziggy };", ""),
            nested_script_body = nested_script
                .strip_prefix("<script type=\"text/javascript\">")
                .unwrap()
                .strip_suffix("</script>")
                .unwrap(),
        ))
        .output()
    {
        assert!(
            output.status.success(),
            "node verification failed: {}",
            String::from_utf8_lossy(&output.stderr)
        );
    }
}

#[test]
fn mutating_or_cloning_route_collection_invalidates_cache_identity() {
    let cache = RouteCache::new();
    let mut base = RouteCollection::new().with_route(RouteDefinition::new("public.a", "a", ["GET"]));

    let first = JsRoutes::with_cache(&base, &cache, JsRoutesConfig::new(), "https://example.test")
        .unwrap()
        .to_payload();
    assert_eq!(first.routes.len(), 1);

    // Cloning and diverging must not collide on the shared cache.
    let mut cloned = base.clone();
    cloned.push(RouteDefinition::new("admin.secret", "admin/secret", ["GET"]));
    let cloned_payload = JsRoutes::with_cache(&cloned, &cache, JsRoutesConfig::new(), "https://example.test")
        .unwrap()
        .to_payload();
    assert!(cloned_payload.routes.contains_key("admin.secret"));

    // Compiling the original again must not see routes added to the clone.
    let orig_again = JsRoutes::with_cache(&base, &cache, JsRoutesConfig::new(), "https://example.test")
        .unwrap()
        .to_payload();
    assert!(!orig_again.routes.contains_key("admin.secret"));

    // Mutating in place via `extend` must refresh cache identity.
    base.extend([RouteDefinition::new("public.b", "b", ["GET"])]);
    let extended = JsRoutes::with_cache(&base, &cache, JsRoutesConfig::new(), "https://example.test")
        .unwrap()
        .to_payload();
    assert!(extended.routes.contains_key("public.b"));
}

#[cfg(unix)]
#[test]
fn relative_output_rejects_symlinks_and_avoids_partial_writes_on_error() {
    use std::os::unix::fs::symlink;

    let base_dir = tempfile::tempdir().unwrap();
    let outside_dir = tempfile::tempdir().unwrap();
    let outside_file = outside_dir.path().join("victim.js");
    std::fs::write(&outside_file, "ORIGINAL").unwrap();

    let routes = RouteCollection::new().with_route(RouteDefinition::new("home", "home", ["GET"]));
    let base = JsRoutes::new(&routes, JsRoutesConfig::new(), "https://example.test").unwrap();

    let linked_dir = base_dir.path().join("resources");
    symlink(outside_dir.path(), &linked_dir).unwrap();
    let err = generate_files(
        &base,
        base_dir.path(),
        &GenerateOptions::new().with_path("resources/victim.js"),
        None,
    )
    .unwrap_err();
    assert!(matches!(err, Error::InvalidPath { .. }));
    assert_eq!(std::fs::read_to_string(&outside_file).unwrap(), "ORIGINAL");

    let real_dir = base_dir.path().join("real");
    std::fs::create_dir_all(&real_dir).unwrap();
    symlink(&outside_file, real_dir.join("out.js")).unwrap();
    let err = generate_files(
        &base,
        base_dir.path(),
        &GenerateOptions::new().with_path("real/out.js"),
        None,
    )
    .unwrap_err();
    assert!(matches!(err, Error::InvalidPath { .. }));
    assert_eq!(std::fs::read_to_string(&outside_file).unwrap(), "ORIGINAL");

    let bad_formatters = OutputFormatters::new().with_types(|_| Err(Error::Formatter("boom".into())));
    let err = generate_files(
        &base,
        base_dir.path(),
        &GenerateOptions::new().with_path("real/atomic.js").with_types(),
        Some(&bad_formatters),
    )
    .unwrap_err();
    assert!(matches!(err, Error::Formatter(_)));
    assert!(!real_dir.join("atomic.js").exists());

    // Regenerating an existing restrictive 0600 file preserves its mode bits.
    use std::os::unix::fs::PermissionsExt as _;
    let restricted = real_dir.join("restricted.js");
    std::fs::write(&restricted, "old").unwrap();
    std::fs::set_permissions(&restricted, std::fs::Permissions::from_mode(0o600)).unwrap();
    generate_files(
        &base,
        base_dir.path(),
        &GenerateOptions::new().with_path("real/restricted.js"),
        None,
    )
    .unwrap();
    let mode = std::fs::metadata(&restricted).unwrap().permissions().mode() & 0o777;
    assert_eq!(
        mode, 0o600,
        "existing 0600 file mode must be preserved on rewrite"
    );
}
