#![allow(missing_docs, clippy::unwrap_used, clippy::expect_used)]

use std::fs;

use laravel::Application;
use laravel::http::Response;
use laravel::testing::{MakesConsoleRequests, MakesHttpRequests};
use laravel_rust_js_routes::{
    GenerateOptions, JsRoutes, JsRoutesConfig, JsRoutesService, JsRoutesServiceProvider, MiddlewareFilter,
    RouteImportOptions, from_route_table, routes_json_response,
};
use serde_json::Value;

mod handlers {
    pub mod posts {
        pub async fn index() -> &'static str {
            "posts"
        }

        pub async fn show() -> &'static str {
            "post"
        }

        pub async fn comment() -> &'static str {
            "comment"
        }
    }

    pub mod admin {
        pub async fn users() -> &'static str {
            "users"
        }
    }

    pub async fn files() -> &'static str {
        "files"
    }

    pub async fn fallback_handler() -> &'static str {
        "404"
    }
}

#[test]
fn imports_route_table_with_names_domains_bindings_wildcards_and_fallbacks() {
    let app = Application::configure()
        .for_testing(env!("CARGO_MANIFEST_DIR"))
        .with_routing(|routing, _| {
            routing.routes(|router| {
                router.get("/posts", handlers::posts::index);
                router.get("/posts/{post:slug}", handlers::posts::show);
                router.domain("{tenant}.example.test").group(|router| {
                    router.get("/posts/{post}/comments/{comment?}", handlers::posts::comment);
                });
                router.get("/files/{*path}", handlers::files);
                router.get("/anonymous", || async { "anon" });
                router.fallback(handlers::fallback_handler);
            });
        })
        .create();

    let import = RouteImportOptions::new()
        .strip_prefix(concat!(module_path!(), "::handlers::"))
        .name(handlers::fallback_handler, "fallback")
        .with_where("posts.show", "post", "[a-z0-9-]+");

    let collection = from_route_table(app.routes(), &import);
    let payload = JsRoutes::new(&collection, JsRoutesConfig::new(), "https://example.test/")
        .unwrap()
        .to_payload();

    // Closures are skipped by default; fallback is ordered last.
    let keys: Vec<&str> = payload.routes.keys().map(String::as_str).collect();
    assert_eq!(
        keys,
        vec!["posts.index", "posts.show", "posts.comment", "files", "fallback"]
    );

    let show = &payload.routes["posts.show"];
    assert_eq!(show.uri, "posts/{post}");
    assert_eq!(show.parameters, vec!["post"]);
    assert_eq!(show.bindings.get("post").map(String::as_str), Some("slug"));
    assert_eq!(show.wheres.get("post").map(String::as_str), Some("[a-z0-9-]+"));

    let comment = &payload.routes["posts.comment"];
    assert_eq!(comment.domain.as_deref(), Some("{tenant}.example.test"));
    assert_eq!(comment.parameters, vec!["tenant", "post", "comment"]);

    let files = &payload.routes["files"];
    assert_eq!(files.uri, "files/{path}");
    assert_eq!(files.wheres.get("path").map(String::as_str), Some(".*"));

    let fallback = &payload.routes["fallback"];
    assert_eq!(fallback.uri, "{fallbackPlaceholder}");
    assert_eq!(
        fallback.wheres.get("fallbackPlaceholder").map(String::as_str),
        Some(".*")
    );
}

#[tokio::test]
async fn service_provider_registers_service_and_ziggy_generate_command() {
    let temp = tempfile::tempdir().unwrap();

    let app = Application::configure()
        .for_testing(temp.path())
        .with_providers(|providers| {
            providers.add(JsRoutesServiceProvider::new());
        })
        .with_config(|config, _| {
            config.app.url = "https://example.test".to_owned();
            config.set(
                JsRoutesConfig::new()
                    .with_except(["internal.*"])
                    .with_group("public", ["posts.*"])
                    .with_group("admin", ["admin.*"])
                    .with_middleware(MiddlewareFilter::None),
            );
            config.set(
                RouteImportOptions::new()
                    .name(handlers::posts::index, "posts.index")
                    .name(handlers::posts::show, "posts.show")
                    .name(handlers::admin::users, "admin.users")
                    .name(handlers::files, "internal.files"),
            );
        })
        .with_routing(|routing, _| {
            routing.routes(|router| {
                router.get("/posts", handlers::posts::index);
                router.get("/posts/{post:slug}", handlers::posts::show);
                router.get("/admin/users", handlers::admin::users);
                router.get("/internal/files", handlers::files);
            });
        })
        .create();

    app.boot().await.unwrap();

    // Run the registered `ziggy:generate --types` command via Laravel's console runner.
    app.command("ziggy:generate --types")
        .await
        .assert_successful()
        .assert_error_output_contains("Files generated!");

    let js = fs::read_to_string(temp.path().join("resources/js/ziggy.js")).unwrap();
    assert!(js.contains("\"posts.index\""));
    assert!(js.contains("\"posts.show\""));
    assert!(!js.contains("internal.files"));

    let dts = fs::read_to_string(temp.path().join("resources/js/ziggy.d.ts")).unwrap();
    assert!(dts.contains("declare module 'ziggy-js'"));
    assert!(dts.contains("\"binding\": \"slug\""));
    assert!(!dts.contains("internal.files"));

    // Run with `--group admin` and `--url`.
    app.command("ziggy:generate resources/js/admin.js --group admin --url https://admin.example.test:8443")
        .await
        .assert_exit_code(0);

    let admin_js = fs::read_to_string(temp.path().join("resources/js/admin.js")).unwrap();
    assert!(admin_js.contains("\"admin.users\""));
    assert!(admin_js.contains("\"port\":8443"));
    assert!(!admin_js.contains("posts.index"));
}

#[tokio::test]
async fn routes_json_endpoint_serves_filtered_payload() {
    async fn ziggy_endpoint() -> laravel::Result<Response> {
        let svc = laravel::resolve::<JsRoutesService>().await?;
        let exporter = svc
            .exporter(None)
            .map_err(|e| std::io::Error::other(e.to_string()))?;
        routes_json_response(&exporter).map_err(|e| std::io::Error::other(e.to_string()).into())
    }

    let app = Application::configure()
        .for_testing(env!("CARGO_MANIFEST_DIR"))
        .with_providers(|providers| {
            providers.add(JsRoutesServiceProvider::new());
        })
        .with_config(|config, _| {
            config.app.url = "https://example.test".to_owned();
            config.set(JsRoutesConfig::new().with_only(["posts.*"]));
            config.set(
                RouteImportOptions::new()
                    .name(handlers::posts::index, "posts.index")
                    .name(handlers::admin::users, "admin.users"),
            );
        })
        .with_routing(|routing, _| {
            routing.routes(|router| {
                router.get("/posts", handlers::posts::index);
                router.get("/admin/users", handlers::admin::users);
                router.get("/api/ziggy", ziggy_endpoint);
            });
        })
        .create();

    app.boot().await.unwrap();
    let svc = app
        .scope(async || laravel::resolve::<JsRoutesService>().await)
        .await
        .unwrap();
    svc.load_route_table(app.routes());

    let response = app.get("/api/ziggy").await;
    response.assert_ok();
    let body: Value = serde_json::from_str(&response.text()).unwrap();
    assert_eq!(body["url"].as_str(), Some("https://example.test"));
    assert!(body["routes"]["posts.index"].is_object());
    assert!(body["routes"].get("admin.users").is_none());

    // Exercise generate_from_route_table directly as well.
    let temp = tempfile::tempdir().unwrap();
    let written = svc
        .generate_from_route_table(
            app.routes(),
            temp.path(),
            "https://example.test",
            &GenerateOptions::new().with_types_only(true),
        )
        .unwrap();
    assert!(written.js_path.is_none());
    assert!(written.types_path.unwrap().is_file());
}

#[cfg(feature = "blade")]
#[tokio::test]
async fn service_provider_wires_routes_directive_into_oxblade_laravel() {
    use oxblade_laravel::{BladeEngine, BladeServiceProvider};

    let temp = tempfile::tempdir().unwrap();
    let views_dir = temp.path().join("resources/views");
    fs::create_dir_all(&views_dir).unwrap();
    fs::write(
        views_dir.join("page.blade.html"),
        "<head>@routes(nonce: 'srv-nonce')</head>",
    )
    .unwrap();

    let app = Application::configure()
        .for_testing(temp.path())
        .with_providers(|providers| {
            providers.add(BladeServiceProvider::new(|_| BladeEngine::new()));
            providers.add(JsRoutesServiceProvider::new());
        })
        .with_config(|config, _| {
            config.app.url = "https://example.test".to_owned();
            config.set(JsRoutesConfig::new().with_except(["admin.*"]));
            config.set(
                RouteImportOptions::new()
                    .name(handlers::posts::index, "posts.index")
                    .name(handlers::admin::users, "admin.users"),
            );
        })
        .with_routing(|routing, _| {
            routing.routes(|router| {
                router.get("/posts", handlers::posts::index);
                router.get("/admin/users", handlers::admin::users);
                router.get("/page", || async { laravel::view::view("page", ()) });
            });
        })
        .create();

    app.boot().await.unwrap();
    let svc = app
        .scope(async || laravel::resolve::<JsRoutesService>().await)
        .await
        .unwrap();
    svc.load_route_table(app.routes());

    let response = app.get("/page").await;
    response.assert_ok();
    let html = response.text();
    assert!(html.contains("<script type=\"text/javascript\" nonce=\"srv-nonce\">const Ziggy="));
    assert!(html.contains("posts.index"));
    assert!(!html.contains("admin.users"));
}

#[test]
fn concurrent_route_reload_never_publishes_withdrawn_routes_into_cache() {
    use laravel_rust_js_routes::{RouteCollection, RouteDefinition};

    let service = JsRoutesService::new(JsRoutesConfig::new(), "https://example.test")
        .with_routes(RouteCollection::new().with_route(RouteDefinition::new("old.secret", "old", ["GET"])));

    // Warm the initial cache with old.secret.
    let before = service.exporter(None).unwrap().to_payload();
    assert!(before.routes.contains_key("old.secret"));

    // Concurrently read while replacing routes with only `public.home`.
    let reader = service.clone();
    let handle = std::thread::spawn(move || {
        for _ in 0..200 {
            let _ = reader.exporter(None).unwrap().to_payload();
        }
    });

    for _ in 0..50 {
        service.set_routes(RouteCollection::new().with_route(RouteDefinition::new(
            "public.home",
            "home",
            ["GET"],
        )));
    }
    handle.join().unwrap();

    // After reload completes, withdrawn route must never reappear from the cache.
    let after = service.exporter(None).unwrap().to_payload();
    assert!(!after.routes.contains_key("old.secret"));
    assert!(after.routes.contains_key("public.home"));
}
