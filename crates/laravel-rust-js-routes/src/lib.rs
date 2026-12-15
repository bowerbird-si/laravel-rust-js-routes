//! Rust port of tightenco/ziggy: export named Laravel routes to JavaScript with filtering, @routes Blade output, file and TypeScript generation, and the route() helper.
//!
//! Upstream: <https://github.com/tighten/ziggy>
//!
//! ```
//! assert_eq!(laravel_rust_js_routes::version(), env!("CARGO_PKG_VERSION"));
//! ```
#![forbid(unsafe_code)]
#![deny(missing_docs)]

/// The version of this crate.
///
/// ```
/// assert!(!laravel_rust_js_routes::version().is_empty());
/// ```
pub fn version() -> &'static str {
    env!("CARGO_PKG_VERSION")
}

#[cfg(test)]
mod tests {
    #[test]
    fn version_is_set() {
        assert_eq!(super::version(), env!("CARGO_PKG_VERSION"));
    }
}
