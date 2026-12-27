# Changelog

All notable changes to this package. The format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and versions follow the package standards'
versioning rules: while the version is `0.x`, a minor release may break, a patch never does.

## [Unreleased]

## [0.4.0] - 2026-12-27

Requires `oxblade` 0.9 (was 0.8) and `laravel-rust` 0.7 (was 0.5).

### Changed

- **Breaking:** requires `oxblade` 0.9 (was 0.8) and `laravel-rust` 0.7 (was 0.5).

### Migration from 0.3
Update your dependencies in `Cargo.toml`.
Before:

```toml
[dependencies]
oxblade = "0.8"
laravel-rust = "0.5"
laravel-rust-js-routes = "0.3"
```

After:

```toml
[dependencies]
oxblade = "0.9"
laravel-rust = "0.7"
laravel-rust-js-routes = "0.4"
```

If you use only `laravel-rust-js-routes-core`, update it to `"0.4"`. The core crate remains independent of Laravel.

## [0.3.0] - 2026-12-22

Requires `oxblade` 0.8 (was 0.7) and `laravel-rust` 0.5 (was 0.4).

### Changed

- **Breaking:** requires `oxblade` 0.8 (was 0.7) and `laravel-rust` 0.5 (was 0.4).

### Added

- A Discord community badge, a "Questions and help" contact in the issue chooser and `SUPPORT.md`.

### Fixed

- The requirement line in the getting-started guide names the current framework version.

### Migration from 0.2

Update your dependencies in `Cargo.toml`.

Before:

```toml
[dependencies]
oxblade = "0.7"
laravel-rust = "0.4"
laravel-rust-js-routes = "0.2"
```

After:

```toml
[dependencies]
oxblade = "0.8"
laravel-rust = "0.5"
laravel-rust-js-routes = "0.3"
```

If you use only `laravel-rust-js-routes-core`, update it to `"0.3"`. The core crate remains independent of Laravel.

## [0.2.0] - 2026-12-17

Requires `oxblade` 0.7 (was 0.6) and `laravel-rust` 0.4 (was 0.3).

### Changed

- **Breaking:** requires `oxblade` 0.7 (was 0.6) and `laravel-rust` 0.4 (was 0.3).

### Migration from 0.1

Update your dependencies in `Cargo.toml`.

Before:

```toml
[dependencies]
oxblade = "0.6"
laravel-rust = "0.3"
laravel-rust-js-routes = "0.1"
```

After:

```toml
[dependencies]
oxblade = "0.7"
laravel-rust = "0.4"
laravel-rust-js-routes = "0.2"
```

If you use only `laravel-rust-js-routes-core`, update it to `"0.2"`. The core crate remains independent of Laravel.

## [0.1.0] - 2026-12-15

### Added

- `laravel-rust-js-routes-core`: framework-free route export payload (`url`, `port`, `defaults`, `routes` with `uri`, `methods`, `parameters`, `bindings`, `wheres`, `domain`, and optional `middleware`), wildcard `only`/`except`/`groups` filtering, `<script>`-escaped `BladeRouteGenerator` (full-script, merge-script, and JSON modes with CSP nonce validation), file and TypeScript declaration generation (`generate_files`), and the verbatim `ziggy-js` helper (`route.umd.js`, `index.js`, `index.d.ts`) synced from `tightenco/ziggy` v2.7.0.
- `laravel-rust-js-routes`: Laravel for Rust adapter importing `laravel::routing::RouteTable` via `from_route_table`, `JsRoutesService` and `JsRoutesServiceProvider` with atomic route reload caching, `routes_json_response` JSON endpoint helper, `ziggy:generate` console command (`--types`, `--types-only`, `--url`, `--group`, `--realpath`), and the optional `oxblade` `@routes` directive (`blade` feature).
- Conformance suite verified against 45 fixtures generated from `tightenco/ziggy` v2.7.0 on PHP 8.5, security regression tests, threat model (`design/threat-model.md`), and three libFuzzer targets (`script_escape`, `filter_routes`, `blade_args`).
- Package documentation and PHP migration notes in [docs/migrating-from-php.md](docs/migrating-from-php.md).
