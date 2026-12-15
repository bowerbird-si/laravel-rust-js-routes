//! `@routes` Blade directive for an `oxblade` environment.
//!
//! PHP equivalent: `Blade::directive('routes', ...)` in `ZiggyServiceProvider::boot()`.

use std::sync::Arc;

use laravel_rust_js_routes_core::{
    BladeOptions, GroupSelection, render_json_tag, render_merge_script, render_script, validate_nonce,
};
use oxblade::check::Signature;
use oxblade::engine::EnvironmentBuilder;
use oxblade::error::{Error as BladeError, ErrorKind, Result as BladeResult};
use oxblade::loader::Loader;
use oxblade::shape::TypeDesc;
use oxblade::value::Value;

use crate::service::JsRoutesService;

const ONCE_KEY: &str = "__laravel_rust_js_routes_generated";
const MAX_GROUP_ITEMS: usize = 256;

/// Register the `@routes` directive on an `oxblade` [`EnvironmentBuilder`].
///
/// Accepts positional or named arguments matching PHP's `@routes($group = null, $nonce = null, $json = false)`:
/// - `@routes`
/// - `@routes('admin')` or `@routes(['admin', 'guest'])`
/// - `@routes(null, 'nonce')` or `@routes(nonce: 'nonce')`
/// - `@routes(json: true)`
/// - `@routes(group: ['admin', 'guest'], nonce: 'nonce', json: false)`
///
/// Uses `oxblade`'s per-render `@once` state so the first non-JSON `@routes` in a render emits the
/// full `<script>` tag and subsequent calls in the same render emit an `Object.assign` merge tag.
///
/// # Errors
///
/// Returns `oxblade`'s registration error if a block directive already uses the name `routes`.
pub fn register<L: Loader>(
    builder: EnvironmentBuilder<L>,
    service: Arc<JsRoutesService>,
) -> BladeResult<EnvironmentBuilder<L>> {
    builder.directive_fn_with_signature(
        "routes",
        move |args, out, context| {
            if context.plain_text() {
                return Err(render_error(
                    "@routes writes a <script> element and cannot be used in a plain-text view",
                ));
            }
            let labels: Vec<Option<&str>> = args.iter_labeled().map(|(label, _)| label).collect();
            let options = parse_arguments(args.values(), &labels)?;

            // Validate nonce before consulting or mutating per-render `once` state.
            if !options.json {
                validate_nonce(options.nonce.as_deref()).map_err(|err| render_error(&err.to_string()))?;
            }

            let exporter = service
                .exporter(options.group.clone())
                .map_err(|err| render_error(&err.to_string()))?;
            let payload = exporter.to_payload();

            let html = if options.json {
                render_json_tag(&payload, Some(service.formatters()))
                    .map_err(|err| render_error(&err.to_string()))?
            } else {
                let mut is_first = false;
                context.stacks().once(ONCE_KEY, || {
                    is_first = true;
                    Ok(())
                })?;

                if is_first {
                    render_script(
                        &payload,
                        !exporter.config().skip_route_function,
                        options.nonce.as_deref(),
                        Some(service.formatters()),
                    )
                    .map_err(|err| render_error(&err.to_string()))?
                } else {
                    render_merge_script(&payload, options.nonce.as_deref(), Some(service.formatters()))
                        .map_err(|err| render_error(&err.to_string()))?
                }
            };

            out.raw(&html)
        },
        signature(),
    )
}

fn signature() -> Signature {
    let list = TypeDesc::List {
        element: Box::new(TypeDesc::String),
        length: None,
    };
    Signature {
        parameters: vec![
            TypeDesc::Option(Box::new(TypeDesc::Union(vec![
                TypeDesc::String,
                list,
                TypeDesc::Bool,
            ]))),
            TypeDesc::Option(Box::new(TypeDesc::Union(vec![TypeDesc::String, TypeDesc::Bool]))),
            TypeDesc::Option(Box::new(TypeDesc::Bool)),
        ],
        variadic: None,
        returns: TypeDesc::Null,
    }
}

fn render_error(message: &str) -> BladeError {
    BladeError::new(ErrorKind::Render, format!("@routes: {message}"), None)
}

fn parse_arguments(values: &[Value<'_>], labels: &[Option<&str>]) -> BladeResult<BladeOptions> {
    let mut group: Option<Option<GroupSelection>> = None;
    let mut nonce: Option<Option<String>> = None;
    let mut json: Option<bool> = None;
    let mut positional_index = 0usize;

    for (value, label) in values.iter().zip(labels) {
        match label {
            Some("group") => {
                if group.is_some() {
                    return Err(render_error("`group` argument was supplied twice"));
                }
                group = Some(parse_group(value)?);
            }
            Some("nonce") => {
                if nonce.is_some() {
                    return Err(render_error("`nonce` argument was supplied twice"));
                }
                nonce = Some(parse_nonce(value)?);
            }
            Some("json") => {
                if json.is_some() {
                    return Err(render_error("`json` argument was supplied twice"));
                }
                json = Some(parse_bool(value)?);
            }
            Some(other) => {
                return Err(render_error(&format!(
                    "`{other}` is not a valid argument; expected `group`, `nonce`, or `json`"
                )));
            }
            None => {
                match positional_index {
                    0 => {
                        if group.is_some() {
                            return Err(render_error("`group` argument was supplied twice"));
                        }
                        group = Some(parse_group(value)?);
                    }
                    1 => {
                        if nonce.is_some() {
                            return Err(render_error("`nonce` argument was supplied twice"));
                        }
                        nonce = Some(parse_nonce(value)?);
                    }
                    2 => {
                        if json.is_some() {
                            return Err(render_error("`json` argument was supplied twice"));
                        }
                        json = Some(parse_bool(value)?);
                    }
                    _ => {
                        return Err(render_error("expected at most 3 arguments: (group, nonce, json)"));
                    }
                }
                positional_index += 1;
            }
        }
    }

    let mut opts = BladeOptions::new().with_json(json.unwrap_or(false));
    if let Some(Some(g)) = group {
        opts = opts.with_group(g);
    }
    if let Some(Some(n)) = nonce {
        opts = opts.with_nonce(n);
    }
    Ok(opts)
}

fn parse_group(value: &Value<'_>) -> BladeResult<Option<GroupSelection>> {
    if is_null(value) {
        return Ok(None);
    }
    if let Some(s) = text(value) {
        return Ok(Some(GroupSelection::Single(s.to_owned())));
    }
    if is_list(value) {
        let entries = value
            .entries(MAX_GROUP_ITEMS)
            .map_err(|_| render_error("group list exceeds maximum size"))?;
        let mut names = Vec::with_capacity(entries.len());
        for (_, item) in entries {
            let Some(s) = text(&item) else {
                return Err(render_error("every group name must be a string"));
            };
            names.push(s.to_owned());
        }
        return Ok(Some(GroupSelection::Many(names)));
    }
    Err(render_error(
        "`group` must be null, a string, or a list of strings",
    ))
}

fn parse_nonce(value: &Value<'_>) -> BladeResult<Option<String>> {
    if is_null(value) {
        return Ok(None);
    }
    if let Some(s) = text(value) {
        return Ok(Some(s.to_owned()));
    }
    Err(render_error("`nonce` must be null or a string"))
}

fn parse_bool(value: &Value<'_>) -> BladeResult<bool> {
    if is_null(value) {
        return Ok(false);
    }
    match value {
        Value::Bool(b) | Value::Json(serde_json::Value::Bool(b)) => Ok(*b),
        _ => Err(render_error("`json` must be a boolean or null")),
    }
}

fn is_null(value: &Value<'_>) -> bool {
    matches!(value, Value::Null | Value::Json(serde_json::Value::Null))
}

fn is_list(value: &Value<'_>) -> bool {
    matches!(value, Value::List(_) | Value::Json(serde_json::Value::Array(_)))
}

fn text<'r>(value: &'r Value<'_>) -> Option<&'r str> {
    match value {
        Value::Str(s) | Value::Html(s) => Some(s),
        other => other.as_str(),
    }
}
