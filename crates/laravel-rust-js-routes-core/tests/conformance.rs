#![allow(missing_docs, clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use laravel_rust_js_routes_core::{
    BladeOptions, BladeRouteGenerator, GenerateOptions, GroupSelection, JsRoutes, JsRoutesConfig,
    MiddlewareFilter, OutputFormatters, ROUTE_UMD_JS, RouteCache, RouteCollection, RouteDefinition,
    generate_files,
};
use serde_json::Value;

fn workspace_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .parent()
        .unwrap()
        .to_path_buf()
}

fn load_pair(group: &str) -> (Vec<Value>, BTreeMap<String, Value>) {
    let root = workspace_root();
    let cases_text = fs::read_to_string(root.join(format!("conformance/cases/{group}.json"))).unwrap();
    let fixtures_text = fs::read_to_string(root.join(format!("conformance/fixtures/{group}.json"))).unwrap();
    let cases_doc: Value = serde_json::from_str(&cases_text).unwrap();
    let fixtures_doc: Value = serde_json::from_str(&fixtures_text).unwrap();

    let cases = cases_doc["cases"].as_array().unwrap().clone();
    let mut expected = BTreeMap::new();
    for entry in fixtures_doc["cases"].as_array().unwrap() {
        let id = entry["id"].as_str().unwrap().to_owned();
        expected.insert(id, entry["out"].clone());
    }
    (cases, expected)
}

fn build_routes(defs: &[Value]) -> RouteCollection {
    let mut collection = RouteCollection::new();
    for def in defs {
        if def.get("fallback").and_then(Value::as_bool).unwrap_or(false) {
            let name = def["name"].as_str().unwrap();
            collection.push(RouteDefinition::fallback(name));
            continue;
        }
        let uri = def["uri"].as_str().unwrap_or("/");
        let methods: Vec<String> = def["methods"]
            .as_array()
            .map(|arr| arr.iter().map(|v| v.as_str().unwrap().to_owned()).collect())
            .unwrap_or_else(|| vec!["GET".to_owned()]);

        let mut route = match def.get("name").and_then(Value::as_str) {
            Some(name) => RouteDefinition::new(name, uri, methods),
            None => RouteDefinition::unnamed(uri, methods),
        };
        if let Some(domain) = def.get("domain").and_then(Value::as_str) {
            route = route.with_domain(domain);
        }
        if let Some(wheres) = def.get("wheres").and_then(Value::as_object) {
            for (k, v) in wheres {
                route = route.with_where(k, v.as_str().unwrap());
            }
        }
        if let Some(mw) = def.get("middleware").and_then(Value::as_array) {
            route = route.with_middleware(mw.iter().map(|v| v.as_str().unwrap()));
        }
        collection.push(route);
    }
    collection
}

fn build_config(cfg: Option<&Value>) -> JsRoutesConfig {
    let mut out = JsRoutesConfig::new();
    let Some(obj) = cfg.and_then(Value::as_object) else {
        return out;
    };
    if let Some(only) = obj.get("only").and_then(Value::as_array) {
        out = out.with_only(only.iter().map(|v| v.as_str().unwrap()));
    }
    if let Some(except) = obj.get("except").and_then(Value::as_array) {
        out = out.with_except(except.iter().map(|v| v.as_str().unwrap()));
    }
    if let Some(groups) = obj.get("groups").and_then(Value::as_object) {
        for (name, val) in groups {
            let patterns: Vec<String> = match val {
                Value::String(s) => vec![s.clone()],
                Value::Array(arr) => arr.iter().map(|v| v.as_str().unwrap().to_owned()).collect(),
                other => panic!("unexpected group pattern value: {other}"),
            };
            out = out.with_group(name, patterns);
        }
    }
    if let Some(mw) = obj.get("middleware") {
        match mw {
            Value::Bool(true) => out = out.with_middleware(MiddlewareFilter::All),
            Value::Bool(false) => out = out.with_middleware(MiddlewareFilter::None),
            Value::Array(arr) => {
                out = out.with_middleware(MiddlewareFilter::Only(
                    arr.iter().map(|v| v.as_str().unwrap().to_owned()).collect(),
                ));
            }
            _ => {}
        }
    }
    if let Some(skip) = obj.get("skip-route-function").and_then(Value::as_bool) {
        out = out.with_skip_route_function(skip);
    }
    if let Some(output) = obj.get("output").and_then(Value::as_object) {
        if let Some(path) = output.get("path").and_then(Value::as_str) {
            out = out.with_output_path(path);
        }
        if let Some(types_path) = output.get("types-path").and_then(Value::as_str) {
            out = out.with_types_path(types_path);
        }
    }
    out
}

fn parse_group(val: Option<&Value>) -> Option<GroupSelection> {
    match val? {
        Value::Null => None,
        Value::String(s) => Some(GroupSelection::Single(s.clone())),
        Value::Array(arr) => Some(GroupSelection::Many(
            arr.iter().map(|v| v.as_str().unwrap().to_owned()).collect(),
        )),
        other => panic!("unexpected group selection: {other}"),
    }
}

fn build_exporter(case: &Value) -> JsRoutes {
    let routes = build_routes(case["routes"].as_array().unwrap());
    let config = build_config(case.get("config"));
    let app_url = case["app_url"].as_str().unwrap_or("http://example.test");
    let url = case.get("url").and_then(Value::as_str).unwrap_or(app_url);

    let mut exporter = JsRoutes::new(&routes, config, url)
        .unwrap()
        .with_optional_group(parse_group(case.get("group")));

    if let Some(defaults) = case.get("defaults").and_then(Value::as_object) {
        for (k, v) in defaults {
            exporter = exporter.with_default(k, v.as_str().unwrap());
        }
    }

    if let Some(filter) = case.get("filter").and_then(Value::as_object) {
        let patterns: Vec<String> = filter["patterns"]
            .as_array()
            .unwrap()
            .iter()
            .map(|v| v.as_str().unwrap().to_owned())
            .collect();
        let include = filter.get("include").and_then(Value::as_bool).unwrap_or(true);
        exporter.filter(patterns, include);
    }

    exporter
}

/// Normalize PHP's empty-array `routes: []` vs JSON object `routes: {}` for comparison.
fn normalize_php_payload(mut value: Value) -> Value {
    if let Some(obj) = value.as_object_mut() {
        if obj
            .get("routes")
            .and_then(Value::as_array)
            .is_some_and(Vec::is_empty)
        {
            obj.insert("routes".to_owned(), Value::Object(serde_json::Map::new()));
        }
        if obj
            .get("defaults")
            .and_then(Value::as_array)
            .is_some_and(Vec::is_empty)
        {
            obj.insert("defaults".to_owned(), Value::Object(serde_json::Map::new()));
        }
    }
    value
}

#[test]
fn payload_fixtures_match_php() {
    let (cases, expected) = load_pair("payload");
    for case in &cases {
        let id = case["id"].as_str().unwrap();
        let exp = &expected[id];
        match case["fn"].as_str().unwrap() {
            "payload" => {
                let exporter = build_exporter(case);
                let actual_json = exporter.to_json().unwrap();
                let actual_val: Value = serde_json::from_str(&actual_json).unwrap();
                let expected_val = normalize_php_payload(exp["payload"].clone());
                assert_eq!(actual_val, expected_val, "case {id} payload mismatch");

                // Also verify key insertion order matches PHP's serialized JSON keys.
                let expected_json_val: Value =
                    normalize_php_payload(serde_json::from_str(exp["json"].as_str().unwrap()).unwrap());
                let actual_keys: Vec<&String> = actual_val["routes"].as_object().unwrap().keys().collect();
                let expected_keys: Vec<&String> =
                    expected_json_val["routes"].as_object().unwrap().keys().collect();
                assert_eq!(actual_keys, expected_keys, "case {id} route order mismatch");
            }
            "cache_clear" => {
                let mut routes = build_routes(case["routes"].as_array().unwrap());
                let cache = RouteCache::new();
                let app_url = case["app_url"].as_str().unwrap();

                let before: Vec<String> =
                    JsRoutes::with_cache(&routes, &cache, JsRoutesConfig::new(), app_url)
                        .unwrap()
                        .to_payload()
                        .routes
                        .keys()
                        .cloned()
                        .collect();

                let added = build_routes(case["added_routes"].as_array().unwrap());
                routes.extend(added.definitions().iter().cloned());

                let cached: Vec<String> =
                    JsRoutes::with_cache(&routes, &cache, JsRoutesConfig::new(), app_url)
                        .unwrap()
                        .to_payload()
                        .routes
                        .keys()
                        .cloned()
                        .collect();

                cache.clear();

                let after_clear: Vec<String> =
                    JsRoutes::with_cache(&routes, &cache, JsRoutesConfig::new(), app_url)
                        .unwrap()
                        .to_payload()
                        .routes
                        .keys()
                        .cloned()
                        .collect();

                // Deliberate cache-identity hardening: mutating `RouteCollection` via `push`/`extend`
                // refreshes its cache identity immediately so stale routes are never served, while
                // `cache.clear()` still clears the cached entries on demand.
                assert_eq!(serde_json::json!(before), exp["before_keys"], "case {id} before");
                assert_eq!(
                    serde_json::json!(cached),
                    exp["after_clear_keys"],
                    "case {id} refreshed on mutation"
                );
                assert_eq!(
                    serde_json::json!(after_clear),
                    exp["after_clear_keys"],
                    "case {id} after_clear"
                );
            }
            other => panic!("unexpected fn {other} in case {id}"),
        }
    }
}

#[test]
fn filtering_fixtures_match_php_and_hardened_divergences() {
    let (cases, expected) = load_pair("filtering");
    for case in &cases {
        let id = case["id"].as_str().unwrap();
        let exp = &expected[id];
        let exporter = build_exporter(case);
        let actual_val: Value = serde_json::from_str(&exporter.to_json().unwrap()).unwrap();

        match id {
            // Hardened fail-closed divergences:
            "filter-group-single" => {
                // Global `except: ["posts.*"]` remains enforced when selecting group `authors: ["home", "posts.*"]`.
                let keys: Vec<&str> = actual_val["routes"]
                    .as_object()
                    .unwrap()
                    .keys()
                    .map(String::as_str)
                    .collect();
                assert_eq!(keys, vec!["home"], "case {id}");
                assert!(
                    exp["payload"]["routes"]
                        .as_object()
                        .unwrap()
                        .contains_key("posts.index")
                );
            }
            "filter-both-only-and-except-php-reference" => {
                // Both `only: ["home", "posts.*"]` and `except: ["posts.store"]` apply together.
                let keys: Vec<&str> = actual_val["routes"]
                    .as_object()
                    .unwrap()
                    .keys()
                    .map(String::as_str)
                    .collect();
                assert_eq!(keys, vec!["home", "posts.index"], "case {id}");
                // Confirm the PHP fixture exists and shows PHP's reference behaviour.
                assert!(
                    exp["payload"]["routes"]
                        .as_object()
                        .unwrap()
                        .contains_key("posts.store")
                );
            }
            "filter-unconfigured-group-php-reference" => {
                // Unconfigured group exports no routes rather than falling back to all routes.
                assert!(
                    actual_val["routes"].as_object().unwrap().is_empty(),
                    "case {id} must fail closed"
                );
                assert!(
                    exp["payload"]["routes"]
                        .as_object()
                        .unwrap()
                        .contains_key("admin.users.index")
                );
            }
            _ => {
                let expected_val = normalize_php_payload(exp["payload"].clone());
                assert_eq!(actual_val, expected_val, "case {id} mismatch");
            }
        }
    }
}

#[test]
fn blade_fixtures_match_php() {
    let (cases, expected) = load_pair("blade");
    for case in &cases {
        let id = case["id"].as_str().unwrap();
        let exp = &expected[id];
        if case["fn"].as_str().unwrap() == "blade_compile" {
            // PHP Blade compiler string assertions are covered by the oxblade directive tests
            // in the adapter crate.
            assert!(exp["compiled"].as_object().unwrap().contains_key("@routes"));
            continue;
        }

        let base = build_exporter(case);
        let mut generator = BladeRouteGenerator::new(base);
        let calls = case["calls"].as_array().unwrap();
        let exp_calls = exp["calls"].as_array().unwrap();
        assert_eq!(calls.len(), exp_calls.len(), "case {id} call count");

        for (idx, (call, exp_call)) in calls.iter().zip(exp_calls).enumerate() {
            let mut opts = BladeOptions::new();
            if let Some(g) = parse_group(call.get("group")) {
                opts = opts.with_group(g);
            }
            if let Some(nonce) = call.get("nonce").and_then(Value::as_str) {
                opts = opts.with_nonce(nonce);
            }
            if call.get("json").and_then(Value::as_bool).unwrap_or(false) {
                opts = opts.with_json(true);
            }
            let html = generator.generate(&opts).unwrap();

            match exp_call["mode"].as_str().unwrap() {
                "script_with_helper" => {
                    let open_tag = exp_call["open_tag"].as_str().unwrap();
                    let close_tag = exp_call["close_tag"].as_str().unwrap();
                    let prefix = format!("{open_tag}const Ziggy=");
                    let suffix = format!(";{ROUTE_UMD_JS}{close_tag}");
                    assert!(html.starts_with(&prefix), "case {id}[{idx}] prefix");
                    assert!(html.ends_with(&suffix), "case {id}[{idx}] suffix");
                    let actual_json_str = &html[prefix.len()..html.len() - suffix.len()];
                    let actual_json: Value = serde_json::from_str(actual_json_str).unwrap();
                    let exp_json: Value =
                        serde_json::from_str(exp_call["ziggy_json"].as_str().unwrap()).unwrap();
                    assert_eq!(actual_json, exp_json, "case {id}[{idx}] json");
                }
                "script_no_helper" => {
                    let exp_html = exp_call["html"].as_str().unwrap();
                    let (act_prefix, act_json, act_suffix) = split_const_ziggy(&html);
                    let (exp_prefix, exp_json, exp_suffix) = split_const_ziggy(exp_html);
                    assert_eq!(act_prefix, exp_prefix, "case {id}[{idx}] open tag");
                    assert_eq!(act_suffix, exp_suffix, "case {id}[{idx}] close tag");
                    assert_eq!(
                        serde_json::from_str::<Value>(act_json).unwrap(),
                        serde_json::from_str::<Value>(exp_json).unwrap(),
                        "case {id}[{idx}] json"
                    );
                }
                "merge" => {
                    let exp_html = exp_call["html"].as_str().unwrap();
                    let (act_prefix, act_json, act_suffix) = split_merge_ziggy(&html);
                    let (exp_prefix, exp_json, exp_suffix) = split_merge_ziggy(exp_html);
                    assert_eq!(act_prefix, exp_prefix, "case {id}[{idx}] open tag");
                    assert_eq!(act_suffix, exp_suffix, "case {id}[{idx}] close tag");
                    assert_eq!(
                        serde_json::from_str::<Value>(act_json).unwrap(),
                        serde_json::from_str::<Value>(exp_json).unwrap(),
                        "case {id}[{idx}] routes json"
                    );
                }
                "json" => {
                    let exp_html = exp_call["html"].as_str().unwrap();
                    let (act_prefix, act_json, act_suffix) = split_json_tag(&html);
                    let (exp_prefix, exp_json, exp_suffix) = split_json_tag(exp_html);
                    assert_eq!(act_prefix, exp_prefix, "case {id}[{idx}] open tag");
                    assert_eq!(act_suffix, exp_suffix, "case {id}[{idx}] close tag");
                    assert_eq!(
                        serde_json::from_str::<Value>(act_json).unwrap(),
                        serde_json::from_str::<Value>(exp_json).unwrap(),
                        "case {id}[{idx}] json"
                    );
                }
                other => panic!("unexpected blade mode {other} in case {id}"),
            }
        }
    }
}

#[test]
fn command_fixtures_match_php() {
    let (cases, expected) = load_pair("command");
    for case in &cases {
        let id = case["id"].as_str().unwrap();
        let exp = &expected[id];
        let temp = tempfile::tempdir().unwrap();

        if let Some(dirs) = case.get("precreate_dirs").and_then(Value::as_array) {
            for dir in dirs {
                fs::create_dir_all(temp.path().join(dir.as_str().unwrap())).unwrap();
            }
        }

        let base = build_exporter(case);
        let args = case["args"].as_object().unwrap();
        let mut opts = GenerateOptions::new();

        if let Some(path) = args.get("path").and_then(Value::as_str) {
            opts = opts.with_path(path);
        }
        if let Some(types) = args.get("types") {
            match types {
                Value::Bool(true) | Value::Null => opts = opts.with_types(),
                Value::String(s) => opts = opts.with_types_path(s),
                _ => {}
            }
        }
        if args.get("types_only").and_then(Value::as_bool).unwrap_or(false) {
            opts = opts.with_types_only(true);
        }
        if args.get("realpath").and_then(Value::as_bool).unwrap_or(false) {
            opts = opts.with_realpath(true);
        }
        if let Some(url) = args.get("url").and_then(Value::as_str) {
            opts = opts.with_url(url);
        }
        if let Some(group) = args.get("group").and_then(Value::as_str) {
            opts = opts.with_group(group);
        }
        if let Some(only) = args.get("only").and_then(Value::as_str) {
            opts = opts.with_only(only.split(','));
        }
        if let Some(except) = args.get("except").and_then(Value::as_str) {
            opts = opts.with_except(except.split(','));
        }

        generate_files(&base, temp.path(), &opts, None).unwrap();

        let exp_files = exp["files"].as_object().unwrap();
        let mut actual_files = BTreeMap::new();
        collect_files(temp.path(), temp.path(), &mut actual_files);

        let exp_keys: Vec<&String> = exp_files.keys().collect();
        let act_keys: Vec<&String> = actual_files.keys().collect();
        assert_eq!(act_keys, exp_keys, "case {id} generated file paths");

        for (rel, exp_content) in exp_files {
            let exp_str = exp_content.as_str().unwrap();
            let act_str = &actual_files[rel];
            if id == "command-group-option" {
                // Global `except: ["admin.*"]` remains enforced even when `--group admin` is passed.
                assert!(act_str.contains("\"routes\":{}"), "case {id}");
                assert!(!act_str.contains("admin.dashboard"), "case {id}");
                assert!(exp_str.contains("admin.dashboard"), "case {id} php reference");
            } else if rel.ends_with(".js") {
                assert_js_file_equivalent(act_str, exp_str, id);
            } else if id == "command-types-empty" {
                // Valid TypeScript empty interface `{}` instead of PHP's `[]`.
                assert_eq!(
                    act_str,
                    "/* This file is generated by Ziggy. */\ndeclare module 'ziggy-js' {\n  interface RouteList {}\n}\nexport {};\n",
                    "case {id}"
                );
            } else {
                assert_eq!(act_str, exp_str, "case {id} d.ts mismatch in {rel}");
            }
        }
    }
}

#[test]
fn custom_output_formatters_work_for_all_five_outputs() {
    let routes = RouteCollection::new().with_route(RouteDefinition::new("home", "home", ["GET"]));
    let exporter = JsRoutes::new(&routes, JsRoutesConfig::new(), "https://example.test").unwrap();
    let formatters = OutputFormatters::new()
        .with_script(|p, _fn, nonce| Ok(format!("SCRIPT:{}:{nonce}", p.url)))
        .with_merge_script(|p, nonce| Ok(format!("MERGE:{}:{nonce}", p.routes.len())))
        .with_json(|p| Ok(format!("JSON:{}", p.routes.len())))
        .with_file(|p| Ok(format!("FILE:{}\n", p.url)))
        .with_types(|p| Ok(format!("TYPES:{}\n", p.routes.len())));

    let mut blade = BladeRouteGenerator::new(exporter.clone()).with_formatters(formatters.clone());
    assert_eq!(
        blade.generate(&BladeOptions::new().with_nonce("abc")).unwrap(),
        "SCRIPT:https://example.test: nonce=\"abc\""
    );
    assert_eq!(
        blade.generate(&BladeOptions::new().with_nonce("abc")).unwrap(),
        "MERGE:1: nonce=\"abc\""
    );
    assert_eq!(
        blade.generate(&BladeOptions::new().with_json(true)).unwrap(),
        "JSON:1"
    );

    let temp = tempfile::tempdir().unwrap();
    let written = generate_files(
        &exporter,
        temp.path(),
        &GenerateOptions::new().with_types(),
        Some(&formatters),
    )
    .unwrap();
    assert_eq!(
        fs::read_to_string(written.js_path.unwrap()).unwrap(),
        "FILE:https://example.test\n"
    );
    assert_eq!(
        fs::read_to_string(written.types_path.unwrap()).unwrap(),
        "TYPES:1\n"
    );
}

#[test]
fn realpath_writes_outside_base_directory() {
    let base_dir = tempfile::tempdir().unwrap();
    let out_dir = tempfile::tempdir().unwrap();
    let target = out_dir.path().join("custom/routes.js");

    let routes = RouteCollection::new().with_route(RouteDefinition::new("home", "home", ["GET"]));
    let exporter = JsRoutes::new(&routes, JsRoutesConfig::new(), "https://example.test").unwrap();

    let written = generate_files(
        &exporter,
        base_dir.path(),
        &GenerateOptions::new()
            .with_path(&target)
            .with_types()
            .with_realpath(true),
        None,
    )
    .unwrap();

    assert_eq!(written.js_path.as_deref(), Some(target.as_path()));
    assert_eq!(
        written.types_path.as_deref(),
        Some(out_dir.path().join("custom/routes.d.ts").as_path())
    );
    assert!(target.is_file());
    assert!(out_dir.path().join("custom/routes.d.ts").is_file());
}

fn split_const_ziggy(html: &str) -> (&str, &str, &str) {
    let marker = ">const Ziggy=";
    let start = html.find(marker).unwrap();
    let open = &html[..start + marker.len()];
    let rest = &html[start + marker.len()..];
    let end = rest.rfind(";</script>").unwrap();
    (open, &rest[..end], &rest[end..])
}

fn split_merge_ziggy(html: &str) -> (&str, &str, &str) {
    let marker = ">Object.assign(Ziggy.routes,";
    let start = html.find(marker).unwrap();
    let open = &html[..start + marker.len()];
    let rest = &html[start + marker.len()..];
    let end = rest.rfind(");</script>").unwrap();
    (open, &rest[..end], &rest[end..])
}

fn split_json_tag(html: &str) -> (&str, &str, &str) {
    let open = "<script id=\"ziggy-routes-json\" type=\"application/json\">";
    let close = "</script>";
    assert!(html.starts_with(open));
    assert!(html.ends_with(close));
    (open, &html[open.len()..html.len() - close.len()], close)
}

fn assert_js_file_equivalent(actual: &str, expected: &str, id: &str) {
    let prefix = "const Ziggy = ";
    let actual_suffix = ";\nif (typeof window !== 'undefined' && typeof window.Ziggy !== 'undefined' && window.Ziggy.routes != null) {\n  for (const [k, v] of Object.entries(window.Ziggy.routes)) {\n    Object.defineProperty(Ziggy.routes, k, { value: v, writable: true, enumerable: true, configurable: true });\n  }\n}\nexport { Ziggy };\n";
    let expected_suffix = ";\nif (typeof window !== 'undefined' && typeof window.Ziggy !== 'undefined') {\n  Object.assign(Ziggy.routes, window.Ziggy.routes);\n}\nexport { Ziggy };\n";
    assert!(actual.starts_with(prefix), "case {id} js prefix");
    assert!(actual.ends_with(actual_suffix), "case {id} js suffix");
    assert!(expected.starts_with(prefix), "case {id} exp js prefix");
    assert!(expected.ends_with(expected_suffix), "case {id} exp js suffix");
    let act_json: Value =
        serde_json::from_str(&actual[prefix.len()..actual.len() - actual_suffix.len()]).unwrap();
    let exp_json: Value =
        serde_json::from_str(&expected[prefix.len()..expected.len() - expected_suffix.len()]).unwrap();
    assert_eq!(act_json, exp_json, "case {id} js payload");
}

fn collect_files(root: &Path, dir: &Path, out: &mut BTreeMap<String, String>) {
    for entry in fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            collect_files(root, &path, out);
        } else {
            let rel = path
                .strip_prefix(root)
                .unwrap()
                .to_string_lossy()
                .replace('\\', "/");
            out.insert(rel, fs::read_to_string(&path).unwrap());
        }
    }
}
