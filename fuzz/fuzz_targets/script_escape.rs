#![no_main]

use laravel_rust_js_routes_core::{
    JsRoutes, JsRoutesConfig, RouteCollection, RouteDefinition, escape_script_json,
    render_file, render_json_tag, render_merge_script, render_script, validate_nonce,
};
use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    let text = String::from_utf8_lossy(data);
    let mut parts = text.splitn(3, '\n');
    let nonce_part = parts.next().unwrap_or("");
    let url_part = parts.next().unwrap_or("https://example.test");
    let rest = parts.next().unwrap_or(text.as_ref());

    // 1. Nonce validation must allow only ASCII [A-Za-z0-9+/=_-].
    let valid_nonce = match validate_nonce(Some(nonce_part)) {
        Ok(valid) => {
            if let Some(v) = valid {
                assert!(
                    v.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'+' | b'/' | b'=' | b'_' | b'-'))
                );
            }
            valid
        }
        Err(_) => None,
    };

    // 2. Fuzz both a dynamic base URL and route metadata (including __proto__ keys).
    let routes = RouteCollection::new()
        .with_route(
            RouteDefinition::new(rest, rest, ["GET"])
                .with_domain(rest)
                .with_where("p", rest),
        )
        .with_route(RouteDefinition::new("__proto__", "proto", ["GET"]));

    let exporter = match JsRoutes::new(&routes, JsRoutesConfig::new(), url_part) {
        Ok(exp) => exp,
        Err(_) => JsRoutes::new(&routes, JsRoutesConfig::new(), "https://example.test")
            .expect("fallback base URL is valid"),
    };

    let payload = exporter.with_default("k", rest).to_payload();
    let json = payload.to_json().expect("payload serialization succeeds");
    let escaped = escape_script_json(&json);
    assert!(!escaped.contains('<'));
    assert!(!escaped.contains('>'));
    assert!(!escaped.contains('&'));
    assert!(!escaped.contains('\u{2028}'));
    assert!(!escaped.contains('\u{2029}'));

    let script = render_script(&payload, false, valid_nonce, None).expect("script renders");
    let merge = render_merge_script(&payload, valid_nonce, None).expect("merge renders");
    let json_tag = render_json_tag(&payload, None).expect("json tag renders");
    let file_js = render_file(&payload, None).expect("file renders");

    assert!(script.contains("JSON.parse("));
    assert!(merge.contains("Object.defineProperties("));
    assert!(file_js.contains("JSON.parse("));

    for rendered in [&script, &merge, &json_tag] {
        let inner = rendered
            .split_once('>')
            .expect("opening tag")
            .1
            .strip_suffix("</script>")
            .expect("closing tag");
        assert!(!inner.to_ascii_lowercase().contains("</script"));
        assert!(!inner.contains("<!--"));
        assert!(!inner.contains('\u{2028}'));
        assert!(!inner.contains('\u{2029}'));
    }
});
