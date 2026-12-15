//! Route list payload (`JsRoutes` / `RoutePayload`), URL parsing, and JSON serialization.

use indexmap::IndexMap;
use serde::{Deserialize, Serialize};

use crate::config::{GroupSelection, JsRoutesConfig};
use crate::error::{Error, Result};
use crate::filter::{apply_config_filters, filter_routes};
use crate::route::{ExportedRoute, RouteCache, RouteCollection};

/// Serialized route payload consumed by `ziggy-js`.
///
/// PHP equivalent: the array/JSON produced by `Ziggy::toArray()` and `Ziggy::jsonSerialize()`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RoutePayload {
    /// Base application URL with trailing slashes trimmed.
    pub url: String,
    /// Explicit port number parsed from `url`, or `None` (`null` in JSON).
    pub port: Option<u16>,
    /// Default URL parameters (serialized as `{}` when empty).
    pub defaults: IndexMap<String, serde_json::Value>,
    /// Exported named routes keyed by route name.
    pub routes: IndexMap<String, ExportedRoute>,
}

impl RoutePayload {
    /// Serialize the payload as compact JSON.
    ///
    /// PHP equivalent: `Ziggy::toJson()`.
    pub fn to_json(&self) -> Result<String> {
        Ok(serde_json::to_string(self)?)
    }

    /// Serialize the payload as compact JSON safe for direct embedding inside an HTML `<script>`
    /// element (`<`, `>`, `&`, U+2028, and U+2029 are escaped).
    pub fn to_script_json(&self) -> Result<String> {
        Ok(crate::output::escape_script_json(&self.to_json()?))
    }

    /// Serialize only the `routes` map as script-safe compact JSON (used by merge scripts).
    pub fn routes_to_script_json(&self) -> Result<String> {
        let json = serde_json::to_string(&self.routes)?;
        Ok(crate::output::escape_script_json(&json))
    }
}

/// Main route exporter mirroring `Tighten\Ziggy\Ziggy`.
#[derive(Clone, Debug)]
pub struct JsRoutes {
    url: String,
    port: Option<u16>,
    defaults: IndexMap<String, serde_json::Value>,
    config: JsRoutesConfig,
    group: Option<GroupSelection>,
    compiled_routes: IndexMap<String, ExportedRoute>,
}

impl JsRoutes {
    /// Build a route exporter from a [`RouteCollection`], configuration, and base URL.
    ///
    /// PHP equivalent: `new Ziggy($group, $url)`.
    pub fn new(routes: &RouteCollection, config: JsRoutesConfig, url: impl AsRef<str>) -> Result<Self> {
        let compiled = routes.compile(&config.middleware);
        Self::from_compiled(compiled, config, url)
    }

    /// Build a route exporter using a shared [`RouteCache`] so repeated instantiations avoid
    /// recompiling routes until [`RouteCache::clear`] is called.
    ///
    /// PHP equivalent: `new Ziggy()` with `Ziggy::$cache` / `Ziggy::clearRoutes()`.
    pub fn with_cache(
        routes: &RouteCollection,
        cache: &RouteCache,
        config: JsRoutesConfig,
        url: impl AsRef<str>,
    ) -> Result<Self> {
        let compiled = cache.get_or_compile(routes, &config.middleware);
        Self::from_compiled(compiled, config, url)
    }

    fn from_compiled(
        compiled_routes: IndexMap<String, ExportedRoute>,
        config: JsRoutesConfig,
        url: impl AsRef<str>,
    ) -> Result<Self> {
        let normalized_url = normalize_base_url(url.as_ref())?;
        let port = extract_explicit_port(&normalized_url);
        Ok(Self {
            url: normalized_url,
            port,
            defaults: IndexMap::new(),
            config,
            group: None,
            compiled_routes,
        })
    }

    /// Select one or more named groups from [`JsRoutesConfig::groups`].
    ///
    /// PHP equivalent: `new Ziggy($group)`.
    #[must_use]
    pub fn with_group(mut self, group: impl Into<GroupSelection>) -> Self {
        self.group = Some(group.into());
        self
    }

    /// Set the optional group selection.
    #[must_use]
    pub fn with_optional_group(mut self, group: Option<GroupSelection>) -> Self {
        self.group = group;
        self
    }

    /// Set default URL parameters (`URL::defaults(...)` in Laravel).
    #[must_use]
    pub fn with_defaults(
        mut self,
        defaults: impl IntoIterator<Item = (impl Into<String>, impl Into<serde_json::Value>)>,
    ) -> Self {
        self.defaults = defaults.into_iter().map(|(k, v)| (k.into(), v.into())).collect();
        self
    }

    /// Add a single default URL parameter (string, number, boolean, or any JSON value).
    #[must_use]
    pub fn with_default(mut self, key: impl Into<String>, value: impl Into<serde_json::Value>) -> Self {
        self.defaults.insert(key.into(), value.into());
        self
    }

    /// Override the base URL (resolving relative paths against the current base URL).
    pub fn with_url(mut self, url_override: impl AsRef<str>) -> Result<Self> {
        let resolved = resolve_url(&self.url, url_override.as_ref())?;
        self.port = extract_explicit_port(&resolved);
        self.url = resolved;
        Ok(self)
    }

    /// Filter the internal route set directly by wildcard patterns.
    ///
    /// PHP equivalent: `Ziggy::filter($filters, $include)`.
    /// Passing an empty slice with `include = true` returns an empty route set.
    pub fn filter(
        &mut self,
        patterns: impl IntoIterator<Item = impl Into<String>>,
        include: bool,
    ) -> &mut Self {
        let patterns: Vec<String> = patterns.into_iter().map(Into::into).collect();
        self.compiled_routes = filter_routes(&self.compiled_routes, &patterns, include);
        self
    }

    /// Return the configured [`JsRoutesConfig`].
    #[must_use]
    pub fn config(&self) -> &JsRoutesConfig {
        &self.config
    }

    /// Return the normalized base URL.
    #[must_use]
    pub fn url(&self) -> &str {
        &self.url
    }

    /// Return the explicit port parsed from [`Self::url`], if any.
    #[must_use]
    pub const fn port(&self) -> Option<u16> {
        self.port
    }

    /// Materialize the filtered [`RoutePayload`].
    ///
    /// PHP equivalent: `Ziggy::toArray()`.
    #[must_use]
    pub fn to_payload(&self) -> RoutePayload {
        let routes = apply_config_filters(&self.compiled_routes, &self.config, self.group.as_ref());
        RoutePayload {
            url: self.url.clone(),
            port: self.port,
            defaults: self.defaults.clone(),
            routes,
        }
    }

    /// Serialize the filtered payload as compact JSON.
    ///
    /// PHP equivalent: `Ziggy::toJson()`.
    pub fn to_json(&self) -> Result<String> {
        self.to_payload().to_json()
    }

    /// Serialize the filtered payload as compact JSON safe for `<script>` embedding.
    pub fn to_script_json(&self) -> Result<String> {
        self.to_payload().to_script_json()
    }
}

/// Normalize a base URL by trimming trailing `/` characters and validating control characters.
pub(crate) fn normalize_base_url(raw: &str) -> Result<String> {
    if raw.chars().any(|c| c.is_control()) {
        return Err(Error::InvalidUrl {
            url: raw.to_owned(),
            reason: "URL contains control characters".to_owned(),
        });
    }
    let trimmed = raw.trim_end_matches('/');
    if trimmed.is_empty() {
        return Err(Error::InvalidUrl {
            url: raw.to_owned(),
            reason: "URL cannot be empty".to_owned(),
        });
    }
    Ok(trimmed.to_owned())
}

/// Resolve an absolute or relative override URL against `app_url`.
///
/// PHP equivalent: `url($this->option('url'))` followed by `rtrim(..., '/')`.
pub fn resolve_url(app_url: &str, override_url: &str) -> Result<String> {
    if override_url.chars().any(|c| c.is_control()) {
        return Err(Error::InvalidUrl {
            url: override_url.to_owned(),
            reason: "URL contains control characters".to_owned(),
        });
    }
    if override_url.is_empty() {
        return normalize_base_url(app_url);
    }
    if url::Url::parse(override_url).is_ok() {
        return normalize_base_url(override_url);
    }
    let base = normalize_base_url(app_url)?;
    let rel = override_url.trim_start_matches('/').trim_end_matches('/');
    if rel.is_empty() {
        Ok(base)
    } else {
        Ok(format!("{base}/{rel}"))
    }
}

/// Extract an explicit numeric port from a URL string, matching PHP's `parse_url($url, PHP_URL_PORT)`.
///
/// Unlike `url::Url::port()`, this preserves explicit default ports such as `:80` on `http://`
/// and `:443` on `https://`, matching PHP's `parse_url`.
#[must_use]
pub fn extract_explicit_port(url_str: &str) -> Option<u16> {
    let parsed = url::Url::parse(url_str).ok()?;
    if let Some(port) = parsed.port() {
        return Some(port);
    }
    // `url::Url::port()` omits default ports (80/443); inspect the raw authority for an explicit port.
    let after_scheme = url_str.split_once("://")?.1;
    let authority = after_scheme.split(['/', '?', '#']).next()?;
    let host_port = authority.rsplit_once('@').map_or(authority, |(_, hp)| hp);
    let port_str = if let Some(rest) = host_port.strip_prefix('[') {
        rest.split_once("]:")?.1
    } else {
        host_port.rsplit_once(':')?.1
    };
    port_str.parse::<u16>().ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn explicit_port_extraction_matches_php_parse_url() {
        assert_eq!(extract_explicit_port("http://example.test"), None);
        assert_eq!(extract_explicit_port("http://example.test:3000"), Some(3000));
        assert_eq!(
            extract_explicit_port("https://api.example.test:8443/sub"),
            Some(8443)
        );
        assert_eq!(extract_explicit_port("http://example.test:80/foo"), Some(80));
        assert_eq!(extract_explicit_port("https://example.test:443"), Some(443));
        assert_eq!(extract_explicit_port("http://[::1]:8080/api"), Some(8080));
        assert_eq!(
            extract_explicit_port("http://user:pass@example.test:9000/app"),
            Some(9000)
        );
    }

    #[test]
    fn resolve_relative_and_absolute_urls() {
        assert_eq!(
            resolve_url("http://example.test/", "/foo/bar").expect("valid"),
            "http://example.test/foo/bar"
        );
        assert_eq!(
            resolve_url("http://example.test", "http://example.org/").expect("valid"),
            "http://example.org"
        );
    }
}
