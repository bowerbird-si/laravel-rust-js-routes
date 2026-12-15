//! Import routes from Laravel for Rust's [`RouteTable`] and serve Ziggy JSON responses.

use indexmap::IndexMap;
use laravel::axum::body::Bytes;
use laravel::http::{Response, header};
use laravel::routing::{RouteHandler, RouteInfo, RouteTable};
use laravel_rust_js_routes_core::{JsRoutes, Result, RouteCollection, RouteDefinition};

/// Content-Type header written by [`routes_json_response`].
pub const JS_ROUTES_JSON_CONTENT_TYPE: &str = "application/json; charset=utf-8";

/// Options controlling how Laravel for Rust [`RouteInfo`] entries are named and enriched when
/// imported from a [`RouteTable`].
///
/// Laravel for Rust identifies routes by their Rust handler function path rather than string route
/// names. By default [`from_route_table`] derives dot-separated names from named function handlers
/// (stripping any configured [`Self::strip_prefixes`]) while skipping closures, non-handler
/// targets, and built-in framework handler prefixes (`laravel::workflow::`,
/// `laravel::broadcast::`, `laravel::routing::`, `laravel_workflow::`, `laravel_http::`,
/// `laravel_core::`, `laravel_broadcast::`) unless explicitly aliased via [`Self::name`].
///
/// If the same handler function is registered on multiple routes, each receives the same exported
/// name and the last registration wins in the compiled map; give distinct handlers (or separate
/// explicit [`RouteDefinition`] entries) when exporting multiple URIs.
#[derive(Clone, Debug)]
#[non_exhaustive]
pub struct RouteImportOptions {
    /// Whether to automatically convert named handler paths (`mod::fn`) to dot names (`mod.fn`).
    pub auto_name_handlers: bool,
    /// Whether to auto-name internal `laravel::` framework routes (default `false`; explicit
    /// aliases via [`Self::name`] or [`Self::alias_handler`] always take effect).
    pub include_framework_routes: bool,
    /// Module path prefixes stripped before converting `::` to `.` (for example `"app::http::handlers::"`).
    pub strip_prefixes: Vec<String>,
    /// Explicit handler path -> route name aliases.
    pub aliases: IndexMap<String, String>,
    /// Additional explicit route-model binding keys keyed by `(route_name, parameter_name)`.
    pub bindings: IndexMap<(String, String), String>,
    /// Additional parameter regex constraints (`wheres`) keyed by `(route_name, parameter_name)`.
    pub wheres: IndexMap<(String, String), String>,
    /// Extra manually defined routes appended alongside imported routes.
    pub extra_routes: Vec<RouteDefinition>,
}

impl Default for RouteImportOptions {
    fn default() -> Self {
        Self {
            auto_name_handlers: true,
            include_framework_routes: false,
            strip_prefixes: Vec::new(),
            aliases: IndexMap::new(),
            bindings: IndexMap::new(),
            wheres: IndexMap::new(),
            extra_routes: Vec::new(),
        }
    }
}

impl RouteImportOptions {
    /// Create default route import options (auto-naming enabled for named handler functions).
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Enable or disable automatic naming from Rust handler paths.
    ///
    /// When `false`, only routes registered via [`Self::name`] or [`Self::alias_handler`] are
    /// exported.
    #[must_use]
    pub fn with_auto_name_handlers(mut self, enabled: bool) -> Self {
        self.auto_name_handlers = enabled;
        self
    }

    /// Include internal `laravel::` framework routes during automatic handler naming.
    #[must_use]
    pub fn with_include_framework_routes(mut self, enabled: bool) -> Self {
        self.include_framework_routes = enabled;
        self
    }

    /// Strip a module path prefix from handler paths before converting `::` to `.`.
    ///
    /// For example, stripping `"my_app::handlers::"` turns `my_app::handlers::posts::show` into
    /// `"posts.show"`.
    #[must_use]
    pub fn strip_prefix(mut self, prefix: impl Into<String>) -> Self {
        self.strip_prefixes.push(prefix.into());
        self
    }

    /// Assign an explicit Ziggy route name to a Laravel for Rust handler function.
    #[must_use]
    pub fn name<H, T>(mut self, _handler: H, route_name: impl Into<String>) -> Self
    where
        H: RouteHandler<T>,
    {
        self.aliases
            .insert(std::any::type_name::<H>().to_owned(), route_name.into());
        self
    }

    /// Assign an explicit Ziggy route name to a handler identified by its `RouteInfo::handler` string.
    #[must_use]
    pub fn alias_handler(mut self, handler_path: impl Into<String>, route_name: impl Into<String>) -> Self {
        self.aliases.insert(handler_path.into(), route_name.into());
        self
    }

    /// Add an explicit route-model binding field for `(route_name, parameter)` (for example
    /// `("posts.show", "post", "slug")`).
    #[must_use]
    pub fn with_binding(
        mut self,
        route_name: impl Into<String>,
        parameter: impl Into<String>,
        field: impl Into<String>,
    ) -> Self {
        self.bindings
            .insert((route_name.into(), parameter.into()), field.into());
        self
    }

    /// Add an explicit parameter regex constraint (`where`) for `(route_name, parameter)`.
    #[must_use]
    pub fn with_where(
        mut self,
        route_name: impl Into<String>,
        parameter: impl Into<String>,
        pattern: impl Into<String>,
    ) -> Self {
        self.wheres
            .insert((route_name.into(), parameter.into()), pattern.into());
        self
    }

    /// Append an extra explicit [`RouteDefinition`].
    #[must_use]
    pub fn with_extra_route(mut self, route: RouteDefinition) -> Self {
        self.extra_routes.push(route);
        self
    }

    fn resolve_name(&self, route: &RouteInfo) -> Option<String> {
        if let Some(alias) = self.aliases.get(&route.handler) {
            return Some(alias.clone());
        }
        if !self.auto_name_handlers {
            return None;
        }
        if !self.include_framework_routes && is_framework_handler(&route.handler) {
            return None;
        }
        derive_handler_name(&route.handler, &self.strip_prefixes)
    }
}

/// Convert a Laravel for Rust [`RouteTable`] into a framework-free [`RouteCollection`].
///
/// PHP equivalent: `Ziggy::nameKeyedRoutes()` reading `app('router')->getRoutes()`.
///
/// - `ANY` methods are expanded to `GET`, `HEAD`, `POST`, `PUT`, `PATCH`, `DELETE`, `OPTIONS`.
/// - Fallback routes (`GET`/`HEAD` ending in `{fallback}`) are marked as fallbacks and placed last.
/// - Scoped `{param:field}` placeholders populate `bindings`, and wildcard `{*param}` placeholders
///   populate `wheres[param] = ".*"`.
/// - Closures and unnamed view/redirect targets are skipped unless explicitly aliased in `options`.
#[must_use]
pub fn from_route_table(routes: &RouteTable, options: &RouteImportOptions) -> RouteCollection {
    let mut collection = RouteCollection::new();

    for info in routes.iter() {
        let Some(name) = options.resolve_name(info) else {
            continue;
        };

        let is_fallback = is_laravel_fallback(info);
        let uri = if is_fallback {
            normalize_fallback_uri(&info.uri)
        } else {
            info.uri.clone()
        };

        let mut def = RouteDefinition::new(name.clone(), uri, info.methods.iter().cloned())
            .with_middleware(info.middleware.iter().cloned())
            .with_fallback(is_fallback);

        if is_fallback {
            def = def.with_where("fallbackPlaceholder", ".*");
        }
        if let Some(domain) = &info.domain {
            def = def.with_domain(domain.clone());
        }
        for ((rname, param), field) in &options.bindings {
            if rname == &name {
                def = def.with_binding(param.clone(), field.clone());
            }
        }
        for ((rname, param), pattern) in &options.wheres {
            if rname == &name {
                def = def.with_where(param.clone(), pattern.clone());
            }
        }

        collection.push(def);
    }

    for extra in &options.extra_routes {
        collection.push(extra.clone());
    }

    collection
}

/// Build an HTTP 200 JSON response containing the serialized Ziggy route payload.
///
/// PHP equivalent: `return response()->json(new Ziggy);`.
pub fn routes_json_response(exporter: &JsRoutes) -> Result<Response> {
    let json = exporter.to_json()?;
    Ok(Response::new(Bytes::from(json)).with_header(header::CONTENT_TYPE, JS_ROUTES_JSON_CONTENT_TYPE))
}

fn is_laravel_fallback(route: &RouteInfo) -> bool {
    let trimmed = route.uri.trim_matches('/');
    route.methods == ["GET", "HEAD"] && trimmed.rsplit('/').next() == Some("{fallback}")
}

fn normalize_fallback_uri(uri: &str) -> String {
    let trimmed = uri.trim_matches('/');
    if trimmed == "{fallback}" {
        "{fallbackPlaceholder}".to_owned()
    } else if let Some(prefix) = trimmed.strip_suffix("/{fallback}") {
        format!("{prefix}/{{fallbackPlaceholder}}")
    } else {
        trimmed.to_owned()
    }
}

fn is_framework_handler(handler: &str) -> bool {
    const PREFIXES: &[&str] = &[
        "laravel::workflow::",
        "laravel::broadcast::",
        "laravel::routing::",
        "laravel_workflow::",
        "laravel_http::",
        "laravel_core::",
        "laravel_broadcast::",
    ];
    PREFIXES.iter().any(|prefix| handler.starts_with(prefix))
}

fn derive_handler_name(handler: &str, strip_prefixes: &[String]) -> Option<String> {
    if handler.is_empty() || handler.contains("{{closure}}") || handler.contains(char::is_whitespace) {
        return None;
    }
    let mut trimmed = handler;
    for prefix in strip_prefixes {
        if let Some(rest) = trimmed.strip_prefix(prefix.as_str()) {
            trimmed = rest;
            break;
        }
    }
    let trimmed = trimmed.trim_start_matches("::");
    if trimmed.is_empty() {
        return None;
    }
    Some(trimmed.replace("::", "."))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn derives_dot_names_from_rust_handler_paths() {
        let prefixes = vec!["my_app::http::handlers::".to_owned()];
        assert_eq!(
            derive_handler_name("my_app::http::handlers::posts::show", &prefixes).as_deref(),
            Some("posts.show")
        );
        assert_eq!(
            derive_handler_name("other::home", &prefixes).as_deref(),
            Some("other.home")
        );
        assert_eq!(derive_handler_name("app::routes::{{closure}}", &prefixes), None);
        assert_eq!(derive_handler_name("view about", &prefixes), None);
        assert_eq!(
            derive_handler_name("redirect 302 Found -> /posts", &prefixes),
            None
        );
    }
}
