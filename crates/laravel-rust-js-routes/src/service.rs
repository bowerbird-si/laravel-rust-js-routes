//! Application service and Laravel for Rust [`ServiceProvider`].

use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock, RwLock};

use indexmap::IndexMap;
use laravel::config::{Config, Env};
use laravel::container::Registrar;
use laravel::context::Context;
use laravel::foundation::ServiceProvider;
use laravel::routing::RouteTable;
use laravel_rust_js_routes_core::{
    BladeOptions, BladeRouteGenerator, GenerateOptions, GeneratedFiles, GroupSelection, JsRoutes,
    JsRoutesConfig, OutputFormatters, Result, RouteCache, RouteCollection, generate_files,
};

use crate::command::ZiggyGenerateCommand;
use crate::routes::{RouteImportOptions, from_route_table};

/// Synchronized route collection + cache pair so replacing routes and publishing compiled cache
/// entries are atomic with respect to one another.
#[derive(Debug, Default)]
struct ServiceRoutesState {
    generation: u64,
    collection: Arc<RouteCollection>,
    cache: RouteCache,
}

/// Container-bound service managing route export configuration, cached routes, and rendering.
///
/// Bound in the application container by [`JsRoutesServiceProvider`] and shared between the
/// `@routes` Blade directive, the `ziggy:generate` console command, and HTTP handlers.
#[derive(Clone, Debug)]
pub struct JsRoutesService {
    config: JsRoutesConfig,
    import_options: RouteImportOptions,
    formatters: OutputFormatters,
    defaults: IndexMap<String, serde_json::Value>,
    fallback_url: String,
    base_path: PathBuf,
    state: Arc<RwLock<ServiceRoutesState>>,
}

impl JsRoutesService {
    /// Create a service with the given configuration and fallback base URL.
    #[must_use]
    pub fn new(config: JsRoutesConfig, fallback_url: impl Into<String>) -> Self {
        Self {
            config,
            import_options: RouteImportOptions::default(),
            formatters: OutputFormatters::default(),
            defaults: IndexMap::new(),
            fallback_url: fallback_url.into(),
            base_path: PathBuf::from("."),
            state: Arc::new(RwLock::new(ServiceRoutesState::default())),
        }
    }

    /// Set the route import options used when reading a [`RouteTable`].
    #[must_use]
    pub fn with_import_options(mut self, options: RouteImportOptions) -> Self {
        self.import_options = options;
        self
    }

    /// Attach custom output formatters (`config('ziggy.output.*')`).
    #[must_use]
    pub fn with_formatters(mut self, formatters: OutputFormatters) -> Self {
        self.formatters = formatters;
        self
    }

    /// Set default URL parameters (`URL::defaults(...)`).
    #[must_use]
    pub fn with_defaults(
        mut self,
        defaults: impl IntoIterator<Item = (impl Into<String>, impl Into<serde_json::Value>)>,
    ) -> Self {
        self.defaults = defaults.into_iter().map(|(k, v)| (k.into(), v.into())).collect();
        self
    }

    /// Set the application base path used by `ziggy:generate`.
    #[must_use]
    pub fn with_base_path(mut self, base_path: impl Into<PathBuf>) -> Self {
        self.base_path = base_path.into();
        self
    }

    /// Preload an explicit [`RouteCollection`].
    #[must_use]
    pub fn with_routes(self, collection: RouteCollection) -> Self {
        self.set_routes(collection);
        self
    }

    /// Atomically replace the stored [`RouteCollection`] and invalidate the compiled route cache.
    pub fn set_routes(&self, collection: RouteCollection) {
        if let Ok(mut guard) = self.state.write() {
            guard.generation = guard.generation.wrapping_add(1);
            guard.collection = Arc::new(collection);
            guard.cache = RouteCache::new();
        }
    }

    /// Import routes from a Laravel for Rust [`RouteTable`] into this service and invalidate the cache.
    pub fn load_route_table(&self, routes: &RouteTable) {
        let collection = from_route_table(routes, &self.import_options);
        self.set_routes(collection);
    }

    /// Clear cached compiled routes. PHP equivalent: `Ziggy::clearRoutes()`.
    pub fn clear_routes(&self) {
        if let Ok(guard) = self.state.write() {
            guard.cache.clear();
        }
    }

    /// Return the active [`JsRoutesConfig`].
    #[must_use]
    pub fn config(&self) -> &JsRoutesConfig {
        &self.config
    }

    /// Return the active [`RouteImportOptions`].
    #[must_use]
    pub fn import_options(&self) -> &RouteImportOptions {
        &self.import_options
    }

    /// Return the active [`OutputFormatters`].
    #[must_use]
    pub fn formatters(&self) -> &OutputFormatters {
        &self.formatters
    }

    /// Return the configured application base path.
    #[must_use]
    pub fn base_path(&self) -> &Path {
        &self.base_path
    }

    /// Resolve the current request origin when running inside a Laravel [`Context`], falling back
    /// to `APP_URL` / `fallback_url` outside a request.
    #[must_use]
    pub fn current_url(&self) -> String {
        if Context::current().is_some() {
            laravel::url::to("/")
        } else {
            self.fallback_url.clone()
        }
    }

    /// Build a [`JsRoutes`] exporter using the service's cached routes and current URL.
    pub fn exporter(&self, group: Option<GroupSelection>) -> Result<JsRoutes> {
        let url = self.current_url();
        self.exporter_for_url(group, &url)
    }

    /// Build a [`JsRoutes`] exporter using the service's cached routes and an explicit URL.
    ///
    /// Reads the collection and its generation-bound [`RouteCache`] together under the same lock
    /// so an in-flight export can never publish stale routes after a concurrent [`Self::set_routes`].
    pub fn exporter_for_url(&self, group: Option<GroupSelection>, url: impl AsRef<str>) -> Result<JsRoutes> {
        let (collection, cache) = self
            .state
            .read()
            .map(|guard| (Arc::clone(&guard.collection), guard.cache.clone()))
            .unwrap_or_else(|_| (Arc::new(RouteCollection::new()), RouteCache::new()));
        let exporter = JsRoutes::with_cache(&collection, &cache, self.config.clone(), url.as_ref())?
            .with_optional_group(group)
            .with_defaults(self.defaults.clone());
        Ok(exporter)
    }

    /// Build a [`JsRoutes`] exporter directly from a live [`RouteTable`].
    pub fn exporter_from_route_table(
        &self,
        routes: &RouteTable,
        group: Option<GroupSelection>,
        url: Option<&str>,
    ) -> Result<JsRoutes> {
        let collection = from_route_table(routes, &self.import_options);
        let effective_url = url.map(str::to_owned).unwrap_or_else(|| self.current_url());
        let exporter = JsRoutes::new(&collection, self.config.clone(), effective_url)?
            .with_optional_group(group)
            .with_defaults(self.defaults.clone());
        Ok(exporter)
    }

    /// Create a fresh per-request [`BladeRouteGenerator`].
    pub fn blade_generator(&self) -> Result<BladeRouteGenerator> {
        let exporter = self.exporter(None)?;
        Ok(BladeRouteGenerator::new(exporter).with_formatters(self.formatters.clone()))
    }

    /// Render a single standalone `<script>` output for `options`.
    pub fn render_blade(&self, options: &BladeOptions) -> Result<String> {
        self.blade_generator()?.generate(options)
    }

    /// Generate JavaScript and/or TypeScript files from `routes` under `base_path`.
    pub fn generate_from_route_table(
        &self,
        routes: &RouteTable,
        base_path: &Path,
        app_url: &str,
        options: &GenerateOptions,
    ) -> Result<GeneratedFiles> {
        let exporter = self.exporter_from_route_table(routes, None, Some(app_url))?;
        generate_files(&exporter, base_path, options, Some(&self.formatters))
    }
}

/// Laravel for Rust service provider registering [`JsRoutesService`], `ziggy:generate`, and
/// (with the `blade` feature) the `@routes` oxblade directive.
///
/// PHP equivalent: `Tighten\Ziggy\ZiggyServiceProvider`.
///
/// Configure [`JsRoutesConfig`] and [`RouteImportOptions`] in `Application::configure().with_config(...)`
/// via `config.set(...)` or `config.section_mut::<JsRoutesConfig>()`.
#[derive(Clone, Debug, Default)]
pub struct JsRoutesServiceProvider {
    service: Arc<OnceLock<Arc<JsRoutesService>>>,
    initial_routes: Option<RouteCollection>,
}

impl JsRoutesServiceProvider {
    /// Create a service provider with default settings.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Preload a [`RouteCollection`] into the bound [`JsRoutesService`].
    #[must_use]
    pub fn with_routes(mut self, routes: RouteCollection) -> Self {
        self.initial_routes = Some(routes);
        self
    }

    fn shared_or_built(&self, config: &Config) -> Arc<JsRoutesService> {
        Arc::clone(self.service.get_or_init(|| {
            let settings = config.get::<JsRoutesConfig>().cloned().unwrap_or_default();
            let import_options = config.get::<RouteImportOptions>().cloned().unwrap_or_default();
            let formatters = config.get::<OutputFormatters>().cloned().unwrap_or_default();
            let fallback_url = if config.app.url.is_empty() {
                "http://localhost".to_owned()
            } else {
                config.app.url.clone()
            };
            let mut svc = JsRoutesService::new(settings, fallback_url)
                .with_import_options(import_options)
                .with_formatters(formatters)
                .with_base_path(&config.app.base_path);
            if let Some(routes) = &self.initial_routes {
                svc = svc.with_routes(routes.clone());
            }
            Arc::new(svc)
        }))
    }
}

impl ServiceProvider for JsRoutesServiceProvider {
    fn config(&self, config: &mut Config, _env: &Env) {
        if config.get::<JsRoutesConfig>().is_none() {
            config.set(JsRoutesConfig::default());
        }
        if config.get::<RouteImportOptions>().is_none() {
            config.set(RouteImportOptions::default());
        }
        #[cfg(feature = "blade")]
        {
            let provider = self.clone();
            oxblade_laravel::try_register_blade_extensions(config, move |builder, config| {
                crate::blade::register(builder, provider.shared_or_built(config))
            });
        }
    }

    fn register(&self, app: &mut Registrar) {
        app.instance_as(self.shared_or_built(app.config()));
        app.commands().add::<ZiggyGenerateCommand>();
    }
}
