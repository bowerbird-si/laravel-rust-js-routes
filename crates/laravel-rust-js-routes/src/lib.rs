//! Rust port of `tightenco/ziggy` v2.7.0 for Laravel for Rust.
//!
//! Exports named Laravel routes to JavaScript with wildcard `only`/`except`/`groups` filtering,
//! script-safe `<script>` HTML output with CSP nonces and JSON mode, an `oxblade` `@routes`
//! directive, the `ziggy:generate` console command (JS and TypeScript `.d.ts` output), and the
//! upstream `ziggy-js` `route()` helper.
//!
//! Community package, not affiliated with Laravel.

#[cfg(feature = "blade")]
pub mod blade;
pub mod command;
pub mod routes;
pub mod service;

pub use command::ZiggyGenerateCommand;
pub use laravel_rust_js_routes_core::{
    BladeOptions, BladeRouteGenerator, Error, ExportedRoute, FileFormatter, GenerateOptions, GeneratedFiles,
    GroupSelection, INDEX_D_TS, INDEX_JS, JsRoutes, JsRoutesConfig, JsonFormatter, MergeScriptFormatter,
    MiddlewareFilter, OutputFormatters, PROVENANCE_JSON, ROUTE_UMD_JS, Result, RouteCache, RouteCollection,
    RouteDefinition, RoutePayload, ScriptFormatter, TypesFormatter, ZIGGY_JS_COMMIT, ZIGGY_JS_VERSION,
    apply_config_filters, escape_script_json, extract_explicit_port, filter_routes, generate_files,
    render_file, render_json_tag, render_merge_script, render_script, render_types, resolve_url,
    validate_nonce, wildcard_match,
};
pub use routes::{JS_ROUTES_JSON_CONTENT_TYPE, RouteImportOptions, from_route_table, routes_json_response};
pub use service::{JsRoutesService, JsRoutesServiceProvider};
