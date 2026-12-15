#![allow(missing_docs, clippy::unwrap_used, clippy::expect_used)]

use laravel_rust_js_routes_core::{
    BladeOptions, BladeRouteGenerator, Error, GenerateOptions, INDEX_D_TS, INDEX_JS, JsRoutes,
    JsRoutesConfig, PROVENANCE_JSON, ROUTE_UMD_JS, RouteCollection, RouteDefinition, ZIGGY_JS_COMMIT,
    ZIGGY_JS_VERSION, escape_script_json, generate_files, render_file, render_json_tag, render_merge_script,
    render_script, validate_nonce,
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

    let empty_single = JsRoutes::new(&routes, cfg, "https://example.test")
        .unwrap()
        .with_group("")
        .to_payload();
    assert!(empty_single.routes.is_empty());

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
