//! Route name wildcard matching and fail-closed `only` / `except` / `groups` filtering.

use indexmap::IndexMap;

use crate::config::{GroupSelection, JsRoutesConfig};
use crate::route::ExportedRoute;

/// Match a route name against a wildcard pattern where `*` matches zero or more characters.
///
/// PHP equivalent: `Illuminate\Support\Str::is($pattern, $value)` (case-sensitive).
/// Uses a two-pointer scan without regex compilation or exponential backtracking.
#[must_use]
pub fn wildcard_match(pattern: &str, value: &str) -> bool {
    if pattern == value {
        return true;
    }
    if pattern.is_empty() {
        return false;
    }

    let p = pattern.as_bytes();
    let v = value.as_bytes();
    let mut pi = 0usize;
    let mut vi = 0usize;
    let mut star_idx: Option<usize> = None;
    let mut match_idx = 0usize;

    while vi < v.len() {
        if pi < p.len() && p[pi] == b'*' {
            star_idx = Some(pi);
            match_idx = vi;
            pi += 1;
        } else if pi < p.len() && p[pi] == v[vi] {
            pi += 1;
            vi += 1;
        } else if let Some(star) = star_idx {
            pi = star + 1;
            match_idx += 1;
            vi = match_idx;
        } else {
            return false;
        }
    }

    while pi < p.len() && p[pi] == b'*' {
        pi += 1;
    }

    pi == p.len()
}

/// Filter a map of routes by wildcard patterns.
///
/// PHP equivalent: `Ziggy::filter($filters, $include)`.
///
/// - An empty `patterns` slice with `include = true` returns an empty map (fails closed).
/// - In exclusion mode (`include = false`), any leading `!` on a pattern is stripped consistently
///   so adding another exclusion pattern can never restore a previously excluded route.
/// - In inclusion mode (`include = true`), all-`!` patterns exclude matching routes, while mixed
///   positive and `!` patterns require matching a positive pattern and no `!` pattern.
#[must_use]
pub fn filter_routes(
    routes: &IndexMap<String, ExportedRoute>,
    patterns: &[String],
    include: bool,
) -> IndexMap<String, ExportedRoute> {
    if patterns.is_empty() {
        return if include { IndexMap::new() } else { routes.clone() };
    }

    if !include {
        return routes
            .iter()
            .filter(|(name, _)| {
                !patterns.iter().any(|pat| {
                    let effective = pat.strip_prefix('!').unwrap_or(pat);
                    wildcard_match(effective, name)
                })
            })
            .map(|(k, v)| (k.clone(), v.clone()))
            .collect();
    }

    let all_negative = patterns.iter().all(|p| p.starts_with('!'));
    if all_negative {
        return routes
            .iter()
            .filter(|(name, _)| {
                !patterns
                    .iter()
                    .any(|p| p.strip_prefix('!').is_some_and(|pat| wildcard_match(pat, name)))
            })
            .map(|(k, v)| (k.clone(), v.clone()))
            .collect();
    }

    routes
        .iter()
        .filter(|(name, _)| {
            let mut matched_positive = false;
            for pattern in patterns {
                if let Some(neg) = pattern.strip_prefix('!') {
                    if wildcard_match(neg, name) {
                        return false;
                    }
                } else if wildcard_match(pattern, name) {
                    matched_positive = true;
                }
            }
            matched_positive
        })
        .map(|(k, v)| (k.clone(), v.clone()))
        .collect()
}

/// Apply [`JsRoutesConfig`] (`only`, `except`, `groups`) to compiled routes.
///
/// Security invariants:
/// - Global `only` and `except` filters always apply, including when a group is selected, so
///   routes excluded by configuration can never be exposed.
/// - An empty `only` list returns an empty map.
/// - Any requested group list that is empty, contains an empty group name, or names an
///   unconfigured group returns an empty map.
#[must_use]
pub fn apply_config_filters(
    routes: &IndexMap<String, ExportedRoute>,
    config: &JsRoutesConfig,
    group: Option<&GroupSelection>,
) -> IndexMap<String, ExportedRoute> {
    let mut current = routes.clone();

    if let Some(only) = config.only.as_deref() {
        current = filter_routes(&current, only, true);
    }
    if let Some(except) = config.except.as_deref() {
        current = filter_routes(&current, except, false);
    }

    let Some(selection) = group else {
        return current;
    };

    let requested: Vec<&str> = match selection {
        GroupSelection::Single(name) => vec![name.as_str()],
        GroupSelection::Many(names) => names.iter().map(String::as_str).collect(),
    };

    if requested.is_empty() {
        return IndexMap::new();
    }

    let mut merged_patterns = Vec::new();
    for name in requested {
        if name.is_empty() {
            return IndexMap::new();
        }
        let Some(patterns) = config.groups.get(name) else {
            return IndexMap::new();
        };
        merged_patterns.extend(patterns.iter().cloned());
    }

    if merged_patterns.is_empty() {
        return IndexMap::new();
    }

    filter_routes(&current, &merged_patterns, true)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wildcard_matching_handles_edges() {
        assert!(wildcard_match("posts.*", "posts.index"));
        assert!(wildcard_match("posts.*", "posts.show.edit"));
        assert!(!wildcard_match("posts.*", "posts"));
        assert!(wildcard_match("posts.s*", "posts.show"));
        assert!(wildcard_match("posts.s*", "posts.store"));
        assert!(!wildcard_match("posts.s*", "posts.index"));
        assert!(wildcard_match("*", "anything"));
        assert!(wildcard_match("*", ""));
        assert!(!wildcard_match("", "home"));
        assert!(wildcard_match("", ""));
        assert!(wildcard_match("foo.bar.*", "foo.bar.baz"));
        assert!(!wildcard_match("foo.bar.*", "foo.bar"));
        // Case-sensitive like PHP Str::is default
        assert!(!wildcard_match("Home", "home"));
        // Literal regex metacharacters do not act as regex
        assert!(wildcard_match("v1.0+beta", "v1.0+beta"));
        assert!(!wildcard_match("v1.0+beta", "v1X0+beta"));
    }
}
