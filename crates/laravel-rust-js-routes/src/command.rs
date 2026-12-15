//! `ziggy:generate` Artisan command. PHP equivalent: `Tighten\Ziggy\CommandRouteGenerator`.

use std::path::PathBuf;

use laravel::console::{Console, clap};
use laravel::container::Inject;
use laravel::foundation::Application;
use laravel_rust_js_routes_core::GenerateOptions;

use crate::service::JsRoutesService;

/// Generate a JavaScript file (and optional TypeScript declarations) containing Ziggy's routes
/// and configuration.
///
/// PHP equivalent: `php artisan ziggy:generate`.
#[derive(clap::Parser, Debug)]
#[command(
    name = "ziggy:generate",
    about = "Generate a JavaScript file containing Ziggy's routes and configuration."
)]
pub struct ZiggyGenerateCommand {
    /// Path to the generated JavaScript file. Default: `resources/js/ziggy.js`.
    pub path: Option<PathBuf>,

    /// Generate a TypeScript declaration file at the given path (default: `<name>.d.ts`).
    #[arg(long, num_args = 0..=1, default_missing_value = "")]
    pub types: Option<String>,

    /// Generate only a TypeScript declaration file.
    #[arg(long = "types-only")]
    pub types_only: bool,

    /// Treat any provided output paths as pre-resolved absolute paths.
    #[arg(long)]
    pub realpath: bool,

    /// Override the base URL in the generated output (absolute URL or relative path).
    #[arg(long)]
    pub url: Option<String>,

    /// Export only the named route group from `JsRoutesConfig::groups`.
    #[arg(long)]
    pub group: Option<String>,

    /// Comma-separated route name patterns to exclude.
    #[arg(long)]
    pub except: Option<String>,

    /// Comma-separated route name patterns to include.
    #[arg(long)]
    pub only: Option<String>,
}

impl ZiggyGenerateCommand {
    /// Convert CLI flags into framework-free [`GenerateOptions`].
    #[must_use]
    pub fn to_options(&self) -> GenerateOptions {
        let mut opts = GenerateOptions::new()
            .with_types_only(self.types_only)
            .with_realpath(self.realpath);

        if let Some(path) = &self.path {
            opts = opts.with_path(path);
        }
        if let Some(types) = &self.types {
            if types.is_empty() || types == "true" {
                opts = opts.with_types();
            } else if types != "false" {
                opts = opts.with_types_path(types);
            }
        }
        if let Some(url) = &self.url {
            opts = opts.with_url(url);
        }
        if let Some(group) = &self.group {
            opts = opts.with_group(group);
        }
        if let Some(except) = &self.except {
            opts = opts.with_except(except.split(',').map(str::trim).filter(|s| !s.is_empty()));
        }
        if let Some(only) = &self.only {
            opts = opts.with_only(only.split(',').map(str::trim).filter(|s| !s.is_empty()));
        }
        opts
    }
}

#[laravel::console::command]
impl ZiggyGenerateCommand {
    async fn handle(
        self,
        app: &Application,
        service: Inject<JsRoutesService>,
        console: &mut Console,
    ) -> laravel::Result<()> {
        let options = self.to_options();
        let app_url = if app.config().app.url.is_empty() {
            "http://localhost"
        } else {
            app.config().app.url.as_str()
        };

        service
            .generate_from_route_table(app.routes(), &app.config().app.base_path, app_url, &options)
            .map_err(|error| std::io::Error::other(error.to_string()))?;

        console.info("Files generated!");
        Ok(())
    }
}
