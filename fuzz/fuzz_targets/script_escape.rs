#![no_main]

use laravel_rust_js_routes_core::{
    JsRoutes, JsRoutesConfig, RouteCollection, RouteDefinition, escape_script_json,
    render_json_tag, render_merge_script, render_script, validate_nonce,
};
use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    let text = String::from_utf8_lossy(data);
    let (nonce_part, rest) = match text.split_once('\n') {
        Some((a, b)) => (a, b),
        None => (text.as_ref(), text.as_ref()),
    };

    // 1. Nonce validation must never accept quotes, angle brackets, or whitespace.
    if let Ok(Some(valid)) = validate_nonce(Some(nonce_part)) {
        assert!(!valid.contains('"'));
        assert!(!valid.contains('\''));
        assert!(!valid.contains('<'));
        assert!(!valid.contains('>'));
        assert!(!valid.chars().any(char::is_whitespace));
    }

    // 2. Script escaping must prevent raw </script, <!--, U+2028, and U+2029.
    let routes = RouteCollection::new().with_route(
        RouteDefinition::new(rest, rest, ["GET"])
            .with_domain(rest)
            .with_where("p", rest),
    );
    if let Ok(exporter) = JsRoutes::new(&routes, JsRoutesConfig::new(), "https://example.test") {
        let payload = exporter.with_default("k", rest).to_payload();
        if let Ok(json) = payload.to_json() {
            let escaped = escape_script_json(&json);
            assert!(!escaped.contains('<'));
            assert!(!escaped.contains('>'));
            assert!(!escaped.contains('&'));
            assert!(!escaped.contains('\u{2028}'));
            assert!(!escaped.contains('\u{2029}'));
        }
        for rendered in [
            render_script(&payload, false, None, None),
            render_merge_script(&payload, None, None),
            render_json_tag(&payload, None),
        ]
        .into_iter()
        .flatten()
        {
            if let Some(inner) = rendered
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
