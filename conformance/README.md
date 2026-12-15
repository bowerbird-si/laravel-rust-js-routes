# Conformance

PHP is the oracle. The pinned PHP project in `php/` runs every case in `cases/` through
`tightenco/ziggy` v2.7.0 and `laravel/framework` v13.46.0 and writes deterministic JSON outputs to
`fixtures/`. Both the Rust port (`laravel-rust-js-routes`) and the Go port (`laravel-go-js-routes`)
test against these committed fixtures.

```text
conformance/
├── cases/       inputs, one case per call or scenario, each with a stable id
├── php/         the Composer project pinning tightenco/ziggy v2.7.0 and generate.php
├── fixtures/    PHP's output, generated and committed, with provenance (manifest.json)
└── generate.sh  the regeneration command named in parity.toml
```

Fixture count (`[fixtures] count` in `parity.toml`) is `total_cases` in `fixtures/manifest.json`:
the total number of case entries across all JSON fixture files listed in `manifest.json`.

For full-script Blade cases where the bundled `dist/route.umd.js` helper is embedded, the fixture
records structural facts (the opening tag, the serialized `Ziggy` JSON, whether the helper was
included, and its SHA-256 digest) rather than repeating the upstream JavaScript bundle.

Regenerate in the pinned image (`[environment] image` in `parity.toml`), then compare:

```sh
scripts/kit parity regenerate
scripts/kit parity check     # fails if the committed fixtures differ from what PHP generates
```

Never edit a fixture by hand. The `php-parity` skill describes cases, diffs and differences from PHP.
