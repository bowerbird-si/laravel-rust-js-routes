//! Framework-free core for `laravel-rust-js-routes`, a Rust port of `tightenco/ziggy` v2.7.0.
//!
//! Exports named Laravel routes to JavaScript with wildcard `only`/`except`/`groups` filtering,
//! script-safe `<script>` HTML output with CSP nonces and JSON mode, ES module and TypeScript
//! `.d.ts` generation, and the upstream `ziggy-js` `route()` helper.
//!
//! Community package, not affiliated with Laravel.

pub mod config;
pub mod error;
pub mod filter;
pub mod js;
pub mod output;
pub mod payload;
pub mod route;

pub use config::{GroupSelection, JsRoutesConfig, MiddlewareFilter};
pub use error::{Error, Result};
pub use filter::{apply_config_filters, filter_routes, wildcard_match};
pub use js::{INDEX_D_TS, INDEX_JS, PROVENANCE_JSON, ROUTE_UMD_JS, ZIGGY_JS_COMMIT, ZIGGY_JS_VERSION};
pub use output::{
    BladeOptions, BladeRouteGenerator, FileFormatter, GenerateOptions, GeneratedFiles, JsonFormatter,
    MergeScriptFormatter, OutputFormatters, ScriptFormatter, TypesFormatter, escape_script_json,
    generate_files, render_file, render_json_tag, render_merge_script, render_script, render_types,
    validate_nonce,
};
pub use payload::{JsRoutes, RoutePayload, extract_explicit_port, resolve_url};
pub use route::{ExportedRoute, RouteCache, RouteCollection, RouteDefinition};
