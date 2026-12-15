//! Route metadata types, URI placeholder parsing, and route collections.

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, RwLock};

use indexmap::IndexMap;
use serde::{Deserialize, Serialize};

static NEXT_COLLECTION_ID: AtomicU64 = AtomicU64::new(1);

fn next_collection_id() -> u64 {
    NEXT_COLLECTION_ID.fetch_add(1, Ordering::Relaxed)
}

/// A single application route definition before filtering and export.
///
/// PHP equivalent: an `Illuminate\Routing\Route` inspected by `Ziggy::nameKeyedRoutes()`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RouteDefinition {
    /// Route name, or `None` for unnamed routes (excluded from export).
    pub name: Option<String>,
    /// Route URI pattern (with or without leading `/`, may include `{param:binding}` or `{param?}`).
    pub uri: String,
    /// Accepted HTTP methods (for example `["GET", "HEAD"]`).
    pub methods: Vec<String>,
    /// Optional custom domain pattern (for example `"{account}.example.test"`).
    pub domain: Option<String>,
    /// Parameter regex constraints (`wheres`).
    pub wheres: IndexMap<String, String>,
    /// Explicit parameter bindings (`param -> field`), merged with `{param:field}` in `uri`.
    pub bindings: IndexMap<String, String>,
    /// Middleware names attached to the route.
    pub middleware: Vec<String>,
    /// Whether this route is a fallback route (ordered after all normal routes).
    pub is_fallback: bool,
}

impl RouteDefinition {
    /// Create a named route definition with the given name, URI, and HTTP methods.
    pub fn new(
        name: impl Into<String>,
        uri: impl Into<String>,
        methods: impl IntoIterator<Item = impl Into<String>>,
    ) -> Self {
        Self {
            name: Some(name.into()),
            uri: uri.into(),
            methods: methods.into_iter().map(Into::into).collect(),
            domain: None,
            wheres: IndexMap::new(),
            bindings: IndexMap::new(),
            middleware: Vec::new(),
            is_fallback: false,
        }
    }

    /// Create an unnamed route definition (excluded from exported payloads).
    pub fn unnamed(uri: impl Into<String>, methods: impl IntoIterator<Item = impl Into<String>>) -> Self {
        Self {
            name: None,
            uri: uri.into(),
            methods: methods.into_iter().map(Into::into).collect(),
            domain: None,
            wheres: IndexMap::new(),
            bindings: IndexMap::new(),
            middleware: Vec::new(),
            is_fallback: false,
        }
    }

    /// Create a named fallback route definition matching PHP's `Route::fallback()->name(...)`.
    pub fn fallback(name: impl Into<String>) -> Self {
        let mut wheres = IndexMap::new();
        wheres.insert("fallbackPlaceholder".to_owned(), ".*".to_owned());
        Self {
            name: Some(name.into()),
            uri: "{fallbackPlaceholder}".to_owned(),
            methods: vec!["GET".to_owned(), "HEAD".to_owned()],
            domain: None,
            wheres,
            bindings: IndexMap::new(),
            middleware: Vec::new(),
            is_fallback: true,
        }
    }

    /// Attach a custom domain pattern to this route.
    #[must_use]
    pub fn with_domain(mut self, domain: impl Into<String>) -> Self {
        self.domain = Some(domain.into());
        self
    }

    /// Add a parameter regex constraint (`where`).
    #[must_use]
    pub fn with_where(mut self, param: impl Into<String>, pattern: impl Into<String>) -> Self {
        self.wheres.insert(param.into(), pattern.into());
        self
    }

    /// Add an explicit route-model binding field for `param`.
    #[must_use]
    pub fn with_binding(mut self, param: impl Into<String>, field: impl Into<String>) -> Self {
        self.bindings.insert(param.into(), field.into());
        self
    }

    /// Attach middleware names to this route.
    #[must_use]
    pub fn with_middleware(mut self, middleware: impl IntoIterator<Item = impl Into<String>>) -> Self {
        self.middleware = middleware.into_iter().map(Into::into).collect();
        self
    }

    /// Mark or unmark this route as a fallback route.
    #[must_use]
    pub fn with_fallback(mut self, is_fallback: bool) -> Self {
        self.is_fallback = is_fallback;
        self
    }
}

/// A compiled route entry as serialized in the `routes` map of the Ziggy JSON payload.
///
/// Empty optional collections and `None` fields are omitted during serialization, matching PHP's
/// `collect(...)->filter()`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExportedRoute {
    /// Normalized URI pattern (without leading `/` except `"/"`, and without `:binding` suffixes).
    pub uri: String,
    /// Accepted HTTP methods.
    pub methods: Vec<String>,
    /// Optional parameter regex constraints.
    #[serde(default, skip_serializing_if = "IndexMap::is_empty")]
    pub wheres: IndexMap<String, String>,
    /// Optional custom domain pattern.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub domain: Option<String>,
    /// Ordered parameter names (domain parameters first, then URI path parameters).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub parameters: Vec<String>,
    /// Route model binding field names per parameter.
    #[serde(default, skip_serializing_if = "IndexMap::is_empty")]
    pub bindings: IndexMap<String, String>,
    /// Included middleware names (present only when configured).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub middleware: Vec<String>,
}

/// Ordered collection of route definitions.
///
/// PHP equivalent: `Ziggy::nameKeyedRoutes()`. Unnamed routes and `generated::*` routes are
/// excluded, and fallback routes are ordered after all normal routes.
#[derive(Debug)]
pub struct RouteCollection {
    id: u64,
    routes: Vec<RouteDefinition>,
}

impl Clone for RouteCollection {
    fn clone(&self) -> Self {
        Self {
            id: next_collection_id(),
            routes: self.routes.clone(),
        }
    }
}

impl Default for RouteCollection {
    fn default() -> Self {
        Self {
            id: next_collection_id(),
            routes: Vec::new(),
        }
    }
}

impl PartialEq for RouteCollection {
    fn eq(&self, other: &Self) -> bool {
        self.routes == other.routes
    }
}

impl Eq for RouteCollection {}

impl RouteCollection {
    /// Create an empty route collection.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Stable identifier for this route collection, used by [`RouteCache`] to prevent cross-collection
    /// cache hits.
    #[must_use]
    pub(crate) const fn id(&self) -> u64 {
        self.id
    }

    /// Push a route definition into the collection.
    pub fn push(&mut self, route: RouteDefinition) {
        self.id = next_collection_id();
        self.routes.push(route);
    }

    /// Builder-style helper to append a route definition.
    #[must_use]
    pub fn with_route(mut self, route: RouteDefinition) -> Self {
        self.push(route);
        self
    }

    /// Extend the collection with multiple route definitions.
    pub fn extend(&mut self, routes: impl IntoIterator<Item = RouteDefinition>) {
        self.id = next_collection_id();
        self.routes.extend(routes);
    }

    /// Return the underlying route definitions in insertion order.
    #[must_use]
    pub fn definitions(&self) -> &[RouteDefinition] {
        &self.routes
    }

    /// Number of raw route definitions (including unnamed routes before compilation).
    #[must_use]
    pub fn len(&self) -> usize {
        self.routes.len()
    }

    /// Whether the collection contains no route definitions.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.routes.is_empty()
    }

    /// Compile all named routes into an insertion-ordered map keyed by route name, with
    /// `generated::*` and unnamed routes removed and fallback routes ordered last.
    pub(crate) fn compile(
        &self,
        middleware_filter: &crate::config::MiddlewareFilter,
    ) -> IndexMap<String, ExportedRoute> {
        let mut normal: IndexMap<String, ExportedRoute> = IndexMap::new();
        let mut fallbacks: IndexMap<String, ExportedRoute> = IndexMap::new();

        for def in &self.routes {
            let Some(name) = def.name.as_deref() else {
                continue;
            };
            if name.is_empty() || name.starts_with("generated::") {
                continue;
            }
            let exported = compile_route(def, middleware_filter);
            if def.is_fallback {
                fallbacks.insert(name.to_owned(), exported);
            } else {
                normal.insert(name.to_owned(), exported);
            }
        }

        for (name, route) in fallbacks {
            normal.insert(name, route);
        }
        normal
    }
}

impl FromIterator<RouteDefinition> for RouteCollection {
    fn from_iter<T: IntoIterator<Item = RouteDefinition>>(iter: T) -> Self {
        Self {
            id: next_collection_id(),
            routes: iter.into_iter().collect(),
        }
    }
}

#[derive(Clone, Debug)]
struct CachedEntry {
    collection_id: u64,
    middleware: crate::config::MiddlewareFilter,
    routes: IndexMap<String, ExportedRoute>,
}

/// Thread-safe cache for compiled routes.
///
/// PHP equivalent: `Ziggy::$cache` and `Ziggy::clearRoutes()`.
/// Cache hits are scoped to both the originating [`RouteCollection`] and [`crate::MiddlewareFilter`]
/// so reusing a cache across distinct collections or middleware settings cannot leak stale routes
/// or middleware metadata.
#[derive(Clone, Debug, Default)]
pub struct RouteCache {
    cached: Arc<RwLock<Option<CachedEntry>>>,
}

impl RouteCache {
    /// Create an empty route cache.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Clear cached routes. PHP equivalent: `Ziggy::clearRoutes()`.
    pub fn clear(&self) {
        if let Ok(mut guard) = self.cached.write() {
            *guard = None;
        }
    }

    /// Return cached compiled routes for `collection` and `middleware_filter`, computing and
    /// storing them on a cache miss.
    pub(crate) fn get_or_compile(
        &self,
        collection: &RouteCollection,
        middleware_filter: &crate::config::MiddlewareFilter,
    ) -> IndexMap<String, ExportedRoute> {
        if let Ok(guard) = self.cached.read()
            && let Some(entry) = guard.as_ref()
            && entry.collection_id == collection.id()
            && &entry.middleware == middleware_filter
        {
            return entry.routes.clone();
        }
        let compiled = collection.compile(middleware_filter);
        if let Ok(mut guard) = self.cached.write() {
            *guard = Some(CachedEntry {
                collection_id: collection.id(),
                middleware: middleware_filter.clone(),
                routes: compiled.clone(),
            });
        }
        compiled
    }
}

/// Compile one [`RouteDefinition`] into an [`ExportedRoute`].
fn compile_route(
    def: &RouteDefinition,
    middleware_filter: &crate::config::MiddlewareFilter,
) -> ExportedRoute {
    let mut parameters = Vec::new();
    let mut wheres = def.wheres.clone();
    let mut bindings = def.bindings.clone();

    if let Some(domain) = def.domain.as_deref() {
        extract_domain_parameters(domain, &mut parameters);
    }

    let parsed = parse_uri(&def.uri);
    for param in parsed.params {
        if !parameters.contains(&param) {
            parameters.push(param);
        }
    }
    for (param, field) in parsed.bindings {
        // Scoped URI bindings override implicit bindings, matching PHP `[...$bindings, ...$route->bindingFields()]`.
        bindings.insert(param, field);
    }
    for (param, pattern) in parsed.wheres {
        wheres.entry(param).or_insert(pattern);
    }

    let middleware = match middleware_filter {
        crate::config::MiddlewareFilter::None => Vec::new(),
        crate::config::MiddlewareFilter::All => def.middleware.clone(),
        crate::config::MiddlewareFilter::Only(allowed) => def
            .middleware
            .iter()
            .filter(|m| allowed.iter().any(|a| a == *m))
            .cloned()
            .collect(),
    };

    ExportedRoute {
        uri: parsed.uri,
        methods: normalize_methods(&def.methods),
        wheres,
        domain: def.domain.clone().filter(|d| !d.is_empty()),
        parameters,
        bindings,
        middleware,
    }
}

fn normalize_methods(methods: &[String]) -> Vec<String> {
    if methods.iter().any(|m| m.eq_ignore_ascii_case("ANY")) {
        return vec![
            "GET".to_owned(),
            "HEAD".to_owned(),
            "POST".to_owned(),
            "PUT".to_owned(),
            "PATCH".to_owned(),
            "DELETE".to_owned(),
            "OPTIONS".to_owned(),
        ];
    }
    let mut out = Vec::with_capacity(methods.len() + 1);
    for method in methods {
        let upper = method.to_ascii_uppercase();
        if !out.contains(&upper) {
            out.push(upper);
        }
    }
    // Laravel automatically pairs HEAD with GET.
    if out.iter().any(|m| m == "GET") && !out.iter().any(|m| m == "HEAD") {
        if let Some(pos) = out.iter().position(|m| m == "GET") {
            out.insert(pos + 1, "HEAD".to_owned());
        } else {
            out.push("HEAD".to_owned());
        }
    }
    out
}

fn extract_domain_parameters(domain: &str, out: &mut Vec<String>) {
    let mut rest = domain;
    while let Some(start) = rest.find('{') {
        let after = &rest[start + 1..];
        let Some(end) = after.find('}') else {
            break;
        };
        let raw = &after[..end];
        let name = raw
            .strip_suffix('?')
            .unwrap_or(raw)
            .split_once(':')
            .map_or(raw.strip_suffix('?').unwrap_or(raw), |(n, _)| n);
        if !name.is_empty() && !out.iter().any(|p| p == name) {
            out.push(name.to_owned());
        }
        rest = &after[end + 1..];
    }
}

struct ParsedUri {
    uri: String,
    params: Vec<String>,
    bindings: Vec<(String, String)>,
    wheres: Vec<(String, String)>,
}

/// Normalize URI (trim leading `/` unless root `"/"`, strip `:field` binding syntax, normalize
/// `{*wildcard}` to `{wildcard}` with `.*` where constraint) and collect parameters/bindings.
fn parse_uri(raw_uri: &str) -> ParsedUri {
    let trimmed = raw_uri.trim_matches('/');
    if trimmed.is_empty() {
        return ParsedUri {
            uri: "/".to_owned(),
            params: Vec::new(),
            bindings: Vec::new(),
            wheres: Vec::new(),
        };
    }

    let mut out = String::with_capacity(trimmed.len());
    let mut params = Vec::new();
    let mut bindings = Vec::new();
    let mut wheres = Vec::new();

    let mut chars = trimmed.char_indices().peekable();
    while let Some((idx, ch)) = chars.next() {
        if ch == '{' {
            // Preserve escaped literal `{{` as `{`? No, Ziggy URIs use single braces for params.
            if let Some(close_rel) = trimmed[idx + 1..].find('}') {
                let inner = &trimmed[idx + 1..idx + 1 + close_rel];
                let optional = inner.ends_with('?');
                let without_opt = inner.strip_suffix('?').unwrap_or(inner);
                let (wildcard, without_star) = match without_opt.strip_prefix('*') {
                    Some(rest) => (true, rest),
                    None => (false, without_opt),
                };
                let (name, field) = match without_star.split_once(':') {
                    Some((n, f)) => (n, Some(f)),
                    None => (without_star, None),
                };

                if !name.is_empty() {
                    params.push(name.to_owned());
                    if let Some(field_name) = field
                        && !field_name.is_empty()
                    {
                        bindings.push((name.to_owned(), field_name.to_owned()));
                    }
                    if wildcard {
                        wheres.push((name.to_owned(), ".*".to_owned()));
                    }
                    out.push('{');
                    out.push_str(name);
                    if optional {
                        out.push('?');
                    }
                    out.push('}');
                } else {
                    out.push('{');
                    out.push_str(inner);
                    out.push('}');
                }

                let target_end = idx + 1 + close_rel;
                while let Some(&(next_idx, _)) = chars.peek() {
                    chars.next();
                    if next_idx == target_end {
                        break;
                    }
                }
                continue;
            }
        }
        out.push(ch);
    }

    ParsedUri {
        uri: out,
        params,
        bindings,
        wheres,
    }
}
