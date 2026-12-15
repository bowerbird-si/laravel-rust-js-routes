//! Configuration types for `laravel-rust-js-routes-core`.

use std::path::PathBuf;

use indexmap::IndexMap;

/// Controls which route middleware names are exported in the payload.
///
/// PHP equivalent: `config('ziggy.middleware')` (`false`, `true`, or `['auth', ...]`).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
#[non_exhaustive]
pub enum MiddlewareFilter {
    /// Omit middleware from every exported route (default).
    #[default]
    None,
    /// Export every middleware attached to each route (`ziggy.middleware = true`).
    All,
    /// Export only middleware names present in this allowlist (`ziggy.middleware = [...]`).
    Only(Vec<String>),
}

/// Which configured route group(s) to select for a payload or directive call.
///
/// PHP equivalent: the `$group` parameter of `new Ziggy($group)` and `@routes($group)`.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum GroupSelection {
    /// Select a single named group from [`JsRoutesConfig::groups`].
    Single(String),
    /// Merge route patterns from multiple named groups in [`JsRoutesConfig::groups`].
    Many(Vec<String>),
}

impl From<&str> for GroupSelection {
    fn from(value: &str) -> Self {
        Self::Single(value.to_owned())
    }
}

impl From<String> for GroupSelection {
    fn from(value: String) -> Self {
        Self::Single(value)
    }
}

impl From<Vec<String>> for GroupSelection {
    fn from(values: Vec<String>) -> Self {
        Self::Many(values)
    }
}

impl<const N: usize> From<[&str; N]> for GroupSelection {
    fn from(values: [&str; N]) -> Self {
        Self::Many(values.into_iter().map(str::to_owned).collect())
    }
}

/// Package configuration.
///
/// PHP equivalent: `config/ziggy.php`.
///
/// Both [`Self::only`] and [`Self::except`] are applied together whenever configured, and global
/// filters remain enforced even when a named group is selected.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct JsRoutesConfig {
    /// Route name wildcard patterns to include (`config('ziggy.only')`).
    pub only: Option<Vec<String>>,
    /// Route name wildcard patterns to exclude (`config('ziggy.except')`).
    pub except: Option<Vec<String>>,
    /// Named route groups mapping group name to wildcard patterns (`config('ziggy.groups')`).
    pub groups: IndexMap<String, Vec<String>>,
    /// Middleware export setting (`config('ziggy.middleware')`).
    pub middleware: MiddlewareFilter,
    /// When `true`, omit the inline `route()` JS helper from `<script>` tags
    /// (`config('ziggy.skip-route-function')`).
    pub skip_route_function: bool,
    /// Default output path for `ziggy:generate` (`config('ziggy.output.path')`, default
    /// `resources/js/ziggy.js`).
    pub output_path: PathBuf,
    /// Optional explicit output path for `.d.ts` declarations (`config('ziggy.output.types-path')`).
    pub types_path: Option<PathBuf>,
}

impl Default for JsRoutesConfig {
    fn default() -> Self {
        Self {
            only: None,
            except: None,
            groups: IndexMap::new(),
            middleware: MiddlewareFilter::None,
            skip_route_function: false,
            output_path: PathBuf::from("resources/js/ziggy.js"),
            types_path: None,
        }
    }
}

impl JsRoutesConfig {
    /// Create a default configuration (`resources/js/ziggy.js`, no filters, middleware omitted).
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Set `only` route name patterns (`config('ziggy.only')`).
    #[must_use]
    pub fn with_only(mut self, patterns: impl IntoIterator<Item = impl Into<String>>) -> Self {
        self.only = Some(patterns.into_iter().map(Into::into).collect());
        self
    }

    /// Set `except` route name patterns (`config('ziggy.except')`).
    #[must_use]
    pub fn with_except(mut self, patterns: impl IntoIterator<Item = impl Into<String>>) -> Self {
        self.except = Some(patterns.into_iter().map(Into::into).collect());
        self
    }

    /// Define a named route group (`config('ziggy.groups.<name>')`).
    #[must_use]
    pub fn with_group(
        mut self,
        name: impl Into<String>,
        patterns: impl IntoIterator<Item = impl Into<String>>,
    ) -> Self {
        self.groups
            .insert(name.into(), patterns.into_iter().map(Into::into).collect());
        self
    }

    /// Set the middleware export mode (`config('ziggy.middleware')`).
    #[must_use]
    pub fn with_middleware(mut self, middleware: MiddlewareFilter) -> Self {
        self.middleware = middleware;
        self
    }

    /// Set whether to omit the inline `route()` JavaScript helper from `<script>` tags.
    #[must_use]
    pub fn with_skip_route_function(mut self, skip: bool) -> Self {
        self.skip_route_function = skip;
        self
    }

    /// Set the default output file path for `ziggy:generate` (`config('ziggy.output.path')`).
    #[must_use]
    pub fn with_output_path(mut self, path: impl Into<PathBuf>) -> Self {
        self.output_path = path.into();
        self
    }

    /// Set the default TypeScript declarations path (`config('ziggy.output.types-path')`).
    #[must_use]
    pub fn with_types_path(mut self, path: impl Into<PathBuf>) -> Self {
        self.types_path = Some(path.into());
        self
    }
}
