//! Shipped `ziggy-js` JavaScript helper and TypeScript declarations, synced verbatim from
//! `tightenco/ziggy` v2.7.0 (MIT, Tighten Co.) via `scripts/sync-ziggy-js.py`.

/// Upstream `tightenco/ziggy` / `ziggy-js` version bundled with this crate.
pub const ZIGGY_JS_VERSION: &str = "2.7.0";

/// Full commit SHA of `tightenco/ziggy` from which the JavaScript assets were synced.
pub const ZIGGY_JS_COMMIT: &str = "332b33cdffae2a110312a19932f7344374653855";

/// Upstream `dist/route.umd.js` inline browser `route()` helper (MIT, Tighten Co.).
///
/// Embedded inside `<script>` tags when [`crate::JsRoutesConfig::skip_route_function`] is `false`.
pub const ROUTE_UMD_JS: &str = include_str!("../assets/ziggy-js/route.umd.js");

/// Upstream `dist/index.js` ESM bundle exporting `route`, `Router`, `ZiggyVue`, and `useRoute`
/// (MIT, Tighten Co.).
pub const INDEX_JS: &str = include_str!("../assets/ziggy-js/index.js");

/// Upstream `src/js/index.d.ts` TypeScript declarations for `ziggy-js` (MIT, Tighten Co.).
pub const INDEX_D_TS: &str = include_str!("../assets/ziggy-js/index.d.ts");

/// Sync provenance metadata (`assets/ziggy-js/PROVENANCE.json`) recording upstream version,
/// commit SHA, licence, and SHA-256 digests.
pub const PROVENANCE_JSON: &str = include_str!("../assets/ziggy-js/PROVENANCE.json");
