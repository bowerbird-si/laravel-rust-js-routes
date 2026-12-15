//! HTML `<script>` rendering, CSP nonce validation, script-safe JSON escaping, ES module file
//! output, TypeScript `.d.ts` declaration generation, and custom output formatters.

use std::fs;
use std::io::Write as _;
use std::path::{Component, Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use cap_std::fs::{Dir, OpenOptions as CapOpenOptions};
#[cfg(unix)]
use cap_std::fs::{OpenOptionsExt as _, PermissionsExt as _};
use indexmap::IndexMap;
use serde::Serialize;

use crate::config::GroupSelection;
use crate::error::{Error, Result};
use crate::js::ROUTE_UMD_JS;
use crate::payload::{JsRoutes, RoutePayload};

/// Maximum accepted length for a CSP nonce value.
const MAX_NONCE_LEN: usize = 512;

/// Escape serialized JSON so it cannot break out of an HTML `<script>` element or terminate a
/// JavaScript line.
///
/// Escapes `<`, `>`, `&`, U+2028 (LINE SEPARATOR), and U+2029 (PARAGRAPH SEPARATOR). All five
/// sequences decode back to the original characters in JSON and JavaScript string literals while
/// preventing `</script>`, `<!--`, `<script`, and legacy JS line-terminator syntax errors.
#[must_use]
pub fn escape_script_json(json: &str) -> String {
    let mut out = String::with_capacity(json.len());
    for ch in json.chars() {
        match ch {
            '<' => out.push_str("\\u003C"),
            '>' => out.push_str("\\u003E"),
            '&' => out.push_str("\\u0026"),
            '\u{2028}' => out.push_str("\\u2028"),
            '\u{2029}' => out.push_str("\\u2029"),
            _ => out.push(ch),
        }
    }
    out
}

/// Validate a CSP nonce for safe inclusion in a double-quoted HTML `nonce="..."` attribute.
///
/// Returns `Ok(None)` when `nonce` is `None` or empty, `Ok(Some(value))` when valid, and
/// `Err(Error::InvalidNonce)` when the nonce contains characters outside `[A-Za-z0-9+/=_-]` or
/// exceeds 512 bytes.
pub fn validate_nonce(nonce: Option<&str>) -> Result<Option<&str>> {
    let Some(value) = nonce else {
        return Ok(None);
    };
    if value.is_empty() {
        return Ok(None);
    }
    if value.len() > MAX_NONCE_LEN {
        return Err(Error::InvalidNonce {
            reason: format!("nonce exceeds maximum length of {MAX_NONCE_LEN} bytes"),
        });
    }
    if !value
        .bytes()
        .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'+' | b'/' | b'=' | b'_' | b'-'))
    {
        return Err(Error::InvalidNonce {
            reason: "nonce may contain only ASCII alphanumeric characters and +/=_-".to_owned(),
        });
    }
    Ok(Some(value))
}

fn format_nonce_attr(nonce: Option<&str>) -> Result<String> {
    match validate_nonce(nonce)? {
        Some(valid) => Ok(format!(" nonce=\"{valid}\"")),
        None => Ok(String::new()),
    }
}

/// Custom script formatter callback (`config('ziggy.output.script')`).
pub type ScriptFormatter = Arc<dyn Fn(&RoutePayload, &str, &str) -> Result<String> + Send + Sync>;

/// Custom merge-script formatter callback (`config('ziggy.output.merge_script')`).
pub type MergeScriptFormatter = Arc<dyn Fn(&RoutePayload, &str) -> Result<String> + Send + Sync>;

/// Custom JSON-tag formatter callback (`config('ziggy.output.json')`).
pub type JsonFormatter = Arc<dyn Fn(&RoutePayload) -> Result<String> + Send + Sync>;

/// Custom ES module file formatter callback (`config('ziggy.output.file')`).
pub type FileFormatter = Arc<dyn Fn(&RoutePayload) -> Result<String> + Send + Sync>;

/// Custom TypeScript `.d.ts` formatter callback (`config('ziggy.output.types')`).
pub type TypesFormatter = Arc<dyn Fn(&RoutePayload) -> Result<String> + Send + Sync>;

/// Optional overrides for the five Ziggy output formatters.
///
/// PHP equivalent: `config('ziggy.output.{script,merge_script,json,file,types}')`.
#[derive(Clone, Default)]
#[non_exhaustive]
pub struct OutputFormatters {
    /// Custom `<script>` formatter `(payload, route_function, nonce_attr) -> html`.
    pub script: Option<ScriptFormatter>,
    /// Custom merge `<script>` formatter `(payload, nonce_attr) -> html`.
    pub merge_script: Option<MergeScriptFormatter>,
    /// Custom `<script type="application/json">` formatter `(payload) -> html`.
    pub json: Option<JsonFormatter>,
    /// Custom ES module file formatter `(payload) -> js`.
    pub file: Option<FileFormatter>,
    /// Custom TypeScript `.d.ts` formatter `(payload) -> dts`.
    pub types: Option<TypesFormatter>,
}

impl std::fmt::Debug for OutputFormatters {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("OutputFormatters")
            .field("script", &self.script.is_some())
            .field("merge_script", &self.merge_script.is_some())
            .field("json", &self.json.is_some())
            .field("file", &self.file.is_some())
            .field("types", &self.types.is_some())
            .finish()
    }
}

impl OutputFormatters {
    /// Create default formatters matching `tightenco/ziggy` v2.7.0.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Set a custom full-script formatter (`config('ziggy.output.script')`).
    #[must_use]
    pub fn with_script<F>(mut self, f: F) -> Self
    where
        F: Fn(&RoutePayload, &str, &str) -> Result<String> + Send + Sync + 'static,
    {
        self.script = Some(Arc::new(f));
        self
    }

    /// Set a custom merge-script formatter (`config('ziggy.output.merge_script')`).
    #[must_use]
    pub fn with_merge_script<F>(mut self, f: F) -> Self
    where
        F: Fn(&RoutePayload, &str) -> Result<String> + Send + Sync + 'static,
    {
        self.merge_script = Some(Arc::new(f));
        self
    }

    /// Set a custom JSON-script formatter (`config('ziggy.output.json')`).
    #[must_use]
    pub fn with_json<F>(mut self, f: F) -> Self
    where
        F: Fn(&RoutePayload) -> Result<String> + Send + Sync + 'static,
    {
        self.json = Some(Arc::new(f));
        self
    }

    /// Set a custom ES module file formatter (`config('ziggy.output.file')`).
    #[must_use]
    pub fn with_file<F>(mut self, f: F) -> Self
    where
        F: Fn(&RoutePayload) -> Result<String> + Send + Sync + 'static,
    {
        self.file = Some(Arc::new(f));
        self
    }

    /// Set a custom TypeScript declarations formatter (`config('ziggy.output.types')`).
    #[must_use]
    pub fn with_types<F>(mut self, f: F) -> Self
    where
        F: Fn(&RoutePayload) -> Result<String> + Send + Sync + 'static,
    {
        self.types = Some(Arc::new(f));
        self
    }
}

fn json_value_has_proto_key(value: &serde_json::Value) -> bool {
    match value {
        serde_json::Value::Object(map) => {
            map.contains_key("__proto__") || map.values().any(json_value_has_proto_key)
        }
        serde_json::Value::Array(items) => items.iter().any(json_value_has_proto_key),
        _ => false,
    }
}

fn payload_has_proto_key(payload: &RoutePayload) -> bool {
    payload.defaults.contains_key("__proto__")
        || payload.defaults.values().any(json_value_has_proto_key)
        || routes_have_proto_key(&payload.routes)
}

fn routes_have_proto_key(routes: &IndexMap<String, crate::route::ExportedRoute>) -> bool {
    routes.iter().any(|(name, route)| {
        name == "__proto__"
            || route.wheres.contains_key("__proto__")
            || route.bindings.contains_key("__proto__")
    })
}

fn script_safe_json_string_literal(raw_json: &str) -> Result<String> {
    let quoted = serde_json::to_string(raw_json)?;
    Ok(escape_script_json(&quoted))
}

/// Render the full `<script type="text/javascript">` element with `const Ziggy=...;` and the
/// optional `ziggy-js` `route()` helper.
///
/// PHP equivalent: `Tighten\Ziggy\Output\Script`.
pub fn render_script(
    payload: &RoutePayload,
    include_route_function: bool,
    nonce: Option<&str>,
    formatters: Option<&OutputFormatters>,
) -> Result<String> {
    let nonce_attr = format_nonce_attr(nonce)?;
    let route_fn = if include_route_function { ROUTE_UMD_JS } else { "" };
    if let Some(custom) = formatters.and_then(|f| f.script.as_ref()) {
        return custom(payload, route_fn, &nonce_attr);
    }
    let init = if payload_has_proto_key(payload) {
        let lit = script_safe_json_string_literal(&payload.to_json()?)?;
        format!("JSON.parse({lit})")
    } else {
        payload.to_script_json()?
    };
    Ok(format!(
        "<script type=\"text/javascript\"{nonce_attr}>const Ziggy={init};{route_fn}</script>"
    ))
}

/// Render the merge `<script type="text/javascript">` element for repeated `@routes` calls in the
/// same request/render.
///
/// PHP equivalent: `Tighten\Ziggy\Output\MergeScript`.
pub fn render_merge_script(
    payload: &RoutePayload,
    nonce: Option<&str>,
    formatters: Option<&OutputFormatters>,
) -> Result<String> {
    let nonce_attr = format_nonce_attr(nonce)?;
    if let Some(custom) = formatters.and_then(|f| f.merge_script.as_ref()) {
        return custom(payload, &nonce_attr);
    }
    if routes_have_proto_key(&payload.routes) {
        let raw_routes = serde_json::to_string(&payload.routes)?;
        let lit = script_safe_json_string_literal(&raw_routes)?;
        return Ok(format!(
            "<script type=\"text/javascript\"{nonce_attr}>Object.defineProperties(Ziggy.routes,Object.getOwnPropertyDescriptors(JSON.parse({lit})));</script>"
        ));
    }
    let routes_json = payload.routes_to_script_json()?;
    Ok(format!(
        "<script type=\"text/javascript\"{nonce_attr}>Object.assign(Ziggy.routes,{routes_json});</script>"
    ))
}

/// Render the CSP-friendly `<script id="ziggy-routes-json" type="application/json">` element.
///
/// PHP equivalent: `Tighten\Ziggy\Output\Json`.
pub fn render_json_tag(payload: &RoutePayload, formatters: Option<&OutputFormatters>) -> Result<String> {
    if let Some(custom) = formatters.and_then(|f| f.json.as_ref()) {
        return custom(payload);
    }
    let json = payload.to_script_json()?;
    Ok(format!(
        "<script id=\"ziggy-routes-json\" type=\"application/json\">{json}</script>"
    ))
}

/// Render the ES module file written by `ziggy:generate`.
///
/// PHP equivalent: `Tighten\Ziggy\Output\File`.
pub fn render_file(payload: &RoutePayload, formatters: Option<&OutputFormatters>) -> Result<String> {
    if let Some(custom) = formatters.and_then(|f| f.file.as_ref()) {
        return custom(payload);
    }
    let init = if payload_has_proto_key(payload) {
        let lit = script_safe_json_string_literal(&payload.to_json()?)?;
        format!("JSON.parse({lit})")
    } else {
        payload.to_script_json()?
    };
    Ok(format!(
        "const Ziggy = {init};\nif (typeof window !== 'undefined' && typeof window.Ziggy !== 'undefined' && window.Ziggy.routes != null) {{\n  for (const [k, v] of Object.entries(window.Ziggy.routes)) {{\n    Object.defineProperty(Ziggy.routes, k, {{ value: v, writable: true, enumerable: true, configurable: true }});\n  }}\n}}\nexport {{ Ziggy }};\n"
    ))
}

#[derive(Serialize)]
struct TypeParam<'a> {
    name: &'a str,
    required: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    binding: Option<&'a str>,
}

/// Render the TypeScript `.d.ts` declaration file written by `ziggy:generate --types`.
///
/// PHP equivalent: `Tighten\Ziggy\Output\Types`. Uses 4-space indentation matching PHP's
/// `JSON_PRETTY_PRINT`.
pub fn render_types(payload: &RoutePayload, formatters: Option<&OutputFormatters>) -> Result<String> {
    if let Some(custom) = formatters.and_then(|f| f.types.as_ref()) {
        return custom(payload);
    }

    let mut route_types: IndexMap<&str, Vec<TypeParam<'_>>> = IndexMap::new();
    for (name, route) in &payload.routes {
        let params = route
            .parameters
            .iter()
            .map(|param| {
                let optional_marker = format!("{param}?");
                let required = !route.uri.contains(&optional_marker);
                let binding = route.bindings.get(param).map(String::as_str);
                TypeParam {
                    name: param.as_str(),
                    required,
                    binding,
                }
            })
            .collect();
        route_types.insert(name.as_str(), params);
    }

    let mut buf = Vec::new();
    let formatter = serde_json::ser::PrettyFormatter::with_indent(b"    ");
    let mut serializer = serde_json::Serializer::with_formatter(&mut buf, formatter);
    route_types.serialize(&mut serializer)?;
    let json = String::from_utf8(buf).map_err(|err| Error::Formatter(err.to_string()))?;

    Ok(format!(
        "/* This file is generated by Ziggy. */\ndeclare module 'ziggy-js' {{\n  interface RouteList {json}\n}}\nexport {{}};\n"
    ))
}

/// Options for one [`BladeRouteGenerator::generate`] call.
///
/// PHP equivalent: `BladeRouteGenerator::generate($group = null, $nonce = null, $json = false)`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
#[non_exhaustive]
pub struct BladeOptions {
    /// Optional group selection (`@routes('admin')` or `@routes(['admin', 'guest'])`).
    pub group: Option<GroupSelection>,
    /// Optional CSP nonce (`@routes(nonce: '...')`).
    pub nonce: Option<String>,
    /// When `true`, emit `<script id="ziggy-routes-json" type="application/json">` (`@routes(json: true)`).
    pub json: bool,
}

impl BladeOptions {
    /// Create default options (no group, no nonce, full script mode).
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Set the route group(s) to export.
    #[must_use]
    pub fn with_group(mut self, group: impl Into<GroupSelection>) -> Self {
        self.group = Some(group.into());
        self
    }

    /// Set the CSP nonce attribute value.
    #[must_use]
    pub fn with_nonce(mut self, nonce: impl Into<String>) -> Self {
        self.nonce = Some(nonce.into());
        self
    }

    /// Toggle JSON-only `<script type="application/json">` output mode.
    #[must_use]
    pub fn with_json(mut self, json: bool) -> Self {
        self.json = json;
        self
    }
}

/// Per-request/per-render Blade `@routes` generator.
///
/// PHP equivalent: `Tighten\Ziggy\BladeRouteGenerator`. Instead of a process-wide static boolean,
/// each instance tracks whether a full script tag has already been emitted for the current render
/// so concurrent HTTP requests never interfere with one another.
#[derive(Clone, Debug)]
pub struct BladeRouteGenerator {
    base: JsRoutes,
    formatters: OutputFormatters,
    generated: bool,
}

impl BladeRouteGenerator {
    /// Create a fresh generator for a single request or render pass.
    #[must_use]
    pub fn new(base: JsRoutes) -> Self {
        Self {
            base,
            formatters: OutputFormatters::default(),
            generated: false,
        }
    }

    /// Attach custom output formatters (`config('ziggy.output.*')`).
    #[must_use]
    pub fn with_formatters(mut self, formatters: OutputFormatters) -> Self {
        self.formatters = formatters;
        self
    }

    /// Reset the per-request generated flag (mirrors Octane resetting `BladeRouteGenerator::$generated`).
    pub fn reset(&mut self) {
        self.generated = false;
    }

    /// Whether a full `<script>` tag has already been emitted on this generator.
    #[must_use]
    pub const fn is_generated(&self) -> bool {
        self.generated
    }

    /// Generate the HTML `<script>` output for one `@routes(...)` call.
    ///
    /// Preserves any group already configured on the base [`JsRoutes`] exporter unless
    /// `options.group` supplies an explicit override.
    ///
    /// PHP equivalent: `BladeRouteGenerator::generate($group, $nonce, $json)`.
    pub fn generate(&mut self, options: &BladeOptions) -> Result<String> {
        let mut exporter = self.base.clone();
        if let Some(group) = &options.group {
            exporter = exporter.with_group(group.clone());
        }
        let payload = exporter.to_payload();

        if options.json {
            return render_json_tag(&payload, Some(&self.formatters));
        }

        if self.generated {
            return render_merge_script(&payload, options.nonce.as_deref(), Some(&self.formatters));
        }

        let html = render_script(
            &payload,
            !exporter.config().skip_route_function,
            options.nonce.as_deref(),
            Some(&self.formatters),
        )?;
        self.generated = true;
        Ok(html)
    }
}

/// Options for file and TypeScript declaration generation (`ziggy:generate`).
///
/// PHP equivalent: `Tighten\Ziggy\CommandRouteGenerator` arguments and options.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
#[non_exhaustive]
pub struct GenerateOptions {
    /// Optional explicit output file or directory path (`path` argument).
    pub path: Option<PathBuf>,
    /// Generate `.d.ts` declarations (`--types`). `Some(None)` uses default/config path;
    /// `Some(Some(path))` writes to that path; `None` omits types unless `types_only` is `true`.
    pub types: Option<Option<PathBuf>>,
    /// Write only the `.d.ts` file without writing the `.js` file (`--types-only`).
    pub types_only: bool,
    /// Treat provided paths as pre-resolved absolute paths (`--realpath`).
    pub realpath: bool,
    /// Override base URL (`--url`).
    pub url: Option<String>,
    /// Select a named group (`--group`).
    pub group: Option<String>,
    /// Exclude patterns (`--except`).
    pub except: Option<Vec<String>>,
    /// Include patterns (`--only`).
    pub only: Option<Vec<String>>,
}

impl GenerateOptions {
    /// Create default `ziggy:generate` options.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Set the output JS path or directory.
    #[must_use]
    pub fn with_path(mut self, path: impl Into<PathBuf>) -> Self {
        self.path = Some(path.into());
        self
    }

    /// Enable `.d.ts` generation at the inferred/configured path (`--types`).
    #[must_use]
    pub fn with_types(mut self) -> Self {
        self.types = Some(None);
        self
    }

    /// Enable `.d.ts` generation at an explicit path (`--types=<path>`).
    #[must_use]
    pub fn with_types_path(mut self, path: impl Into<PathBuf>) -> Self {
        self.types = Some(Some(path.into()));
        self
    }

    /// Generate only `.d.ts` without writing the `.js` file (`--types-only`).
    #[must_use]
    pub fn with_types_only(mut self, types_only: bool) -> Self {
        self.types_only = types_only;
        self
    }

    /// Treat output paths as absolute (`--realpath`).
    #[must_use]
    pub fn with_realpath(mut self, realpath: bool) -> Self {
        self.realpath = realpath;
        self
    }

    /// Override the exported base URL (`--url`).
    #[must_use]
    pub fn with_url(mut self, url: impl Into<String>) -> Self {
        self.url = Some(url.into());
        self
    }

    /// Select a named route group (`--group`).
    #[must_use]
    pub fn with_group(mut self, group: impl Into<String>) -> Self {
        self.group = Some(group.into());
        self
    }

    /// Exclude routes matching wildcard patterns (`--except`).
    #[must_use]
    pub fn with_except(mut self, patterns: impl IntoIterator<Item = impl Into<String>>) -> Self {
        self.except = Some(patterns.into_iter().map(Into::into).collect());
        self
    }

    /// Include only routes matching wildcard patterns (`--only`).
    #[must_use]
    pub fn with_only(mut self, patterns: impl IntoIterator<Item = impl Into<String>>) -> Self {
        self.only = Some(patterns.into_iter().map(Into::into).collect());
        self
    }
}

/// Paths written by [`generate_files`].
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct GeneratedFiles {
    /// Path of the generated `.js` file, if written.
    pub js_path: Option<PathBuf>,
    /// Path of the generated `.d.ts` file, if written.
    pub types_path: Option<PathBuf>,
}

/// Generate the JavaScript routes file and/or TypeScript declarations on disk.
///
/// PHP equivalent: `CommandRouteGenerator::handle()`.
///
/// Security invariants:
/// - When `options.realpath` is `false`, relative paths cannot traverse above `base_path` (`..`
///   components are rejected with [`Error::InvalidPath`]).
/// - When both `options.only` and `options.except` are provided, both filters apply so excluded
///   routes are never exposed.
pub fn generate_files(
    base: &JsRoutes,
    base_path: &Path,
    options: &GenerateOptions,
    formatters: Option<&OutputFormatters>,
) -> Result<GeneratedFiles> {
    let mut exporter = base.clone();

    if let Some(group) = &options.group {
        exporter = exporter.with_group(group.clone());
    }
    if let Some(url) = &options.url {
        exporter = exporter.with_url(url)?;
    }

    // Apply CLI filters; when both --only and --except are given, enforce both (fail closed).
    if let Some(only) = &options.only {
        exporter.filter(only.iter().cloned(), true);
    }
    if let Some(except) = &options.except {
        exporter.filter(except.iter().cloned(), false);
    }

    let payload = exporter.to_payload();
    let config = exporter.config();

    let raw_path = options.path.clone().unwrap_or_else(|| config.output_path.clone());
    let base_handle = if options.realpath {
        None
    } else {
        let canonical_base = fs::canonicalize(base_path).map_err(|source| Error::Io {
            path: base_path.to_path_buf(),
            source,
        })?;
        let dir = Dir::open_ambient_dir(&canonical_base, cap_std::ambient_authority()).map_err(|source| {
            Error::Io {
                path: canonical_base.clone(),
                source,
            }
        })?;
        Some((canonical_base, dir))
    };

    let initial_target = resolve_target(base_handle.as_ref(), &raw_path, options.realpath)?;

    let effective_raw = if target_is_dir(&initial_target, base_handle.as_ref())? {
        let mut dir_path = raw_path;
        dir_path.push("ziggy");
        dir_path
    } else {
        raw_path
    };

    let stem = strip_js_ts_suffix(&effective_raw);

    // Validate all paths and render all outputs before writing any file to disk.
    let js_plan = if !options.types_only {
        let target_raw = append_extension(&stem, ".js");
        let target = resolve_target(base_handle.as_ref(), &target_raw, options.realpath)?;
        let content = render_file(&payload, formatters)?;
        Some((target, content))
    } else {
        None
    };

    let wants_types = options.types.is_some() || options.types_only;
    let types_plan = if wants_types {
        let target_raw = match &options.types {
            Some(Some(custom)) => custom.clone(),
            _ => config
                .types_path
                .clone()
                .unwrap_or_else(|| append_extension(&stem, ".d.ts")),
        };
        let target = resolve_target(base_handle.as_ref(), &target_raw, options.realpath)?;
        let content = render_types(&payload, formatters)?;
        Some((target, content))
    } else {
        None
    };

    let js_path = match js_plan {
        Some((target, content)) => Some(write_target(&target, base_handle.as_ref(), &content)?),
        None => None,
    };
    let types_path = match types_plan {
        Some((target, content)) => Some(write_target(&target, base_handle.as_ref(), &content)?),
        None => None,
    };

    Ok(GeneratedFiles { js_path, types_path })
}

enum ResolvedTarget {
    Contained {
        canonical_base: PathBuf,
        relative_parts: Vec<std::ffi::OsString>,
    },
    Realpath(PathBuf),
}

fn resolve_target(
    base_handle: Option<&(PathBuf, Dir)>,
    raw: &Path,
    realpath: bool,
) -> Result<ResolvedTarget> {
    if raw.as_os_str().is_empty() {
        return Err(Error::InvalidPath {
            path: raw.to_path_buf(),
            reason: "output path cannot be empty".to_owned(),
        });
    }
    if realpath {
        return Ok(ResolvedTarget::Realpath(raw.to_path_buf()));
    }
    let Some((canonical_base, base_dir)) = base_handle else {
        return Err(Error::InvalidPath {
            path: raw.to_path_buf(),
            reason: "missing base directory handle for contained path".to_owned(),
        });
    };
    let mut parts = Vec::new();
    for component in raw.components() {
        match component {
            Component::RootDir | Component::CurDir => {}
            Component::Normal(part) => parts.push(part.to_os_string()),
            Component::ParentDir => {
                return Err(Error::InvalidPath {
                    path: raw.to_path_buf(),
                    reason: "relative output path may not contain `..` (pass --realpath for explicit paths)"
                        .to_owned(),
                });
            }
            Component::Prefix(_) => {
                return Err(Error::InvalidPath {
                    path: raw.to_path_buf(),
                    reason: "drive prefix requires --realpath".to_owned(),
                });
            }
        }
    }
    if parts.is_empty() {
        return Err(Error::InvalidPath {
            path: raw.to_path_buf(),
            reason: "output path resolved to base directory".to_owned(),
        });
    }
    // Walk existing path components through the capability-anchored directory handle so symlinks
    // are rejected before any file is written.
    let mut current = base_dir.try_clone().map_err(|source| Error::Io {
        path: canonical_base.clone(),
        source,
    })?;
    let mut display = canonical_base.clone();
    for (idx, part) in parts.iter().enumerate() {
        display.push(part);
        match current.symlink_metadata(part) {
            Ok(meta) => {
                if meta.is_symlink() {
                    return Err(Error::InvalidPath {
                        path: display,
                        reason: "relative output path may not traverse or overwrite symlinks (pass --realpath for explicit paths)".to_owned(),
                    });
                }
                let is_last = idx + 1 == parts.len();
                if !is_last {
                    if !meta.is_dir() {
                        return Err(Error::InvalidPath {
                            path: display,
                            reason: "parent path exists and is not a directory".to_owned(),
                        });
                    }
                    current = current.open_dir(part).map_err(|source| Error::Io {
                        path: display.clone(),
                        source,
                    })?;
                }
            }
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => break,
            Err(source) => {
                return Err(Error::Io {
                    path: display,
                    source,
                });
            }
        }
    }
    Ok(ResolvedTarget::Contained {
        canonical_base: canonical_base.clone(),
        relative_parts: parts,
    })
}

fn target_is_dir(target: &ResolvedTarget, base_handle: Option<&(PathBuf, Dir)>) -> Result<bool> {
    match target {
        ResolvedTarget::Realpath(path) => Ok(path.is_dir()),
        ResolvedTarget::Contained {
            canonical_base,
            relative_parts,
        } => {
            let Some((_, base_dir)) = base_handle else {
                return Ok(false);
            };
            let mut current = base_dir.try_clone().map_err(|source| Error::Io {
                path: canonical_base.clone(),
                source,
            })?;
            let mut display = canonical_base.clone();
            let Some((last, parents)) = relative_parts.split_last() else {
                return Ok(false);
            };
            for part in parents {
                display.push(part);
                match current.symlink_metadata(part) {
                    Ok(meta) => {
                        if meta.is_symlink() {
                            return Err(Error::InvalidPath {
                                path: display,
                                reason: "relative output path may not traverse symlinks".to_owned(),
                            });
                        }
                        if !meta.is_dir() {
                            return Ok(false);
                        }
                        current = current.open_dir(part).map_err(|source| Error::Io {
                            path: display.clone(),
                            source,
                        })?;
                    }
                    Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(false),
                    Err(source) => {
                        return Err(Error::Io {
                            path: display,
                            source,
                        });
                    }
                }
            }
            display.push(last);
            match current.symlink_metadata(last) {
                Ok(meta) => {
                    if meta.is_symlink() {
                        return Err(Error::InvalidPath {
                            path: display,
                            reason: "relative output path may not be a symlink".to_owned(),
                        });
                    }
                    Ok(meta.is_dir())
                }
                Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(false),
                Err(source) => Err(Error::Io {
                    path: display,
                    source,
                }),
            }
        }
    }
}

fn strip_js_ts_suffix(path: &Path) -> PathBuf {
    let text = path.to_string_lossy();
    let stripped = text
        .strip_suffix(".d.ts")
        .or_else(|| text.strip_suffix(".ts"))
        .or_else(|| text.strip_suffix(".js"))
        .unwrap_or(&text);
    PathBuf::from(stripped)
}

fn append_extension(stem: &Path, suffix: &str) -> PathBuf {
    let mut os = stem.as_os_str().to_os_string();
    os.push(suffix);
    PathBuf::from(os)
}

static NEXT_TMP_COUNTER: AtomicU64 = AtomicU64::new(1);

fn write_target(
    target: &ResolvedTarget,
    base_handle: Option<&(PathBuf, Dir)>,
    content: &str,
) -> Result<PathBuf> {
    match target {
        ResolvedTarget::Realpath(path) => {
            if let Some(parent) = path.parent()
                && !parent.as_os_str().is_empty()
            {
                fs::create_dir_all(parent).map_err(|source| Error::Io {
                    path: parent.to_path_buf(),
                    source,
                })?;
            }
            fs::write(path, content).map_err(|source| Error::Io {
                path: path.clone(),
                source,
            })?;
            Ok(path.clone())
        }
        ResolvedTarget::Contained {
            canonical_base,
            relative_parts,
        } => {
            let Some((_, base_dir)) = base_handle else {
                return Err(Error::InvalidPath {
                    path: canonical_base.clone(),
                    reason: "missing base directory handle for contained write".to_owned(),
                });
            };
            let Some((file_name, parent_parts)) = relative_parts.split_last() else {
                return Err(Error::InvalidPath {
                    path: canonical_base.clone(),
                    reason: "output path resolved to base directory".to_owned(),
                });
            };
            let mut current = base_dir.try_clone().map_err(|source| Error::Io {
                path: canonical_base.clone(),
                source,
            })?;
            let mut display = canonical_base.clone();
            for part in parent_parts {
                display.push(part);
                match current.symlink_metadata(part) {
                    Ok(meta) => {
                        if meta.is_symlink() {
                            return Err(Error::InvalidPath {
                                path: display,
                                reason: "relative output path may not traverse symlinks".to_owned(),
                            });
                        }
                        if !meta.is_dir() {
                            return Err(Error::InvalidPath {
                                path: display,
                                reason: "parent path exists and is not a directory".to_owned(),
                            });
                        }
                    }
                    Err(err) if err.kind() == std::io::ErrorKind::NotFound => {
                        if let Err(source) = current.create_dir(part)
                            && source.kind() != std::io::ErrorKind::AlreadyExists
                        {
                            return Err(Error::Io {
                                path: display,
                                source,
                            });
                        }
                    }
                    Err(source) => {
                        return Err(Error::Io {
                            path: display,
                            source,
                        });
                    }
                }
                // `cap-std`'s `open_dir` anchors the lookup to `current`'s open handle and
                // refuses to escape `base_dir` even under concurrent directory swaps.
                current = current.open_dir(part).map_err(|source| {
                    if current.symlink_metadata(part).is_ok_and(|meta| meta.is_symlink()) {
                        Error::InvalidPath {
                            path: display.clone(),
                            reason: "relative output path may not traverse symlinks".to_owned(),
                        }
                    } else {
                        Error::Io {
                            path: display.clone(),
                            source,
                        }
                    }
                })?;
            }
            let dest = display.join(file_name);
            let existing_perms = match current.symlink_metadata(file_name) {
                Ok(meta) => {
                    if meta.is_symlink() {
                        return Err(Error::InvalidPath {
                            path: dest,
                            reason: "relative output destination may not be a symlink".to_owned(),
                        });
                    }
                    if meta.is_dir() {
                        return Err(Error::InvalidPath {
                            path: dest,
                            reason: "relative output destination exists and is a directory".to_owned(),
                        });
                    }
                    Some(meta.permissions())
                }
                Err(err) if err.kind() == std::io::ErrorKind::NotFound => None,
                Err(source) => return Err(Error::Io { path: dest, source }),
            };
            let nonce = NEXT_TMP_COUNTER.fetch_add(1, Ordering::Relaxed);
            let tmp_name = format!(".ziggy-tmp-{}-{nonce}", std::process::id());
            let tmp_display = display.join(&tmp_name);
            let mut open_opts = CapOpenOptions::new();
            open_opts.write(true).create_new(true);
            #[cfg(unix)]
            if let Some(perms) = &existing_perms {
                open_opts.mode(perms.mode() & 0o7777);
            }
            let mut file = current
                .open_with(&tmp_name, &open_opts)
                .map_err(|source| Error::Io {
                    path: tmp_display.clone(),
                    source,
                })?;
            if let Err(source) = file.write_all(content.as_bytes()).and_then(|()| file.flush()) {
                drop(file);
                let _ = current.remove_file(&tmp_name);
                return Err(Error::Io {
                    path: tmp_display,
                    source,
                });
            }
            #[cfg(unix)]
            if let Some(perms) = existing_perms
                && let Err(source) = file.set_permissions(perms)
            {
                drop(file);
                let _ = current.remove_file(&tmp_name);
                return Err(Error::Io {
                    path: tmp_display,
                    source,
                });
            }
            drop(file);
            if current
                .symlink_metadata(file_name)
                .is_ok_and(|meta| meta.is_symlink())
            {
                let _ = current.remove_file(&tmp_name);
                return Err(Error::InvalidPath {
                    path: dest,
                    reason: "relative output destination may not be a symlink".to_owned(),
                });
            }
            if let Err(source) = current.rename(&tmp_name, &current, file_name) {
                let _ = current.remove_file(&tmp_name);
                return Err(Error::Io { path: dest, source });
            }
            Ok(dest)
        }
    }
}
