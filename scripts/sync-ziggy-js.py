#!/usr/bin/env python3
"""Sync shipped ziggy-js assets verbatim from tightenco/ziggy at the pinned commit.

Reads [upstream] from parity.toml, copies the MIT-licensed ziggy-js files verbatim into
crates/laravel-rust-js-routes-core/assets/ziggy-js/, and writes PROVENANCE.json with the
upstream version, commit SHA, licence, and SHA-256 digests.

Usage:
  python3 scripts/sync-ziggy-js.py --source /path/to/tighten/ziggy
  python3 scripts/sync-ziggy-js.py --download
  python3 scripts/sync-ziggy-js.py --check
"""

from __future__ import annotations

import argparse
import hashlib
import io
import json
import sys
import tarfile
import tomllib
import urllib.request
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
PARITY_TOML = ROOT / "parity.toml"
ASSETS_DIR = ROOT / "crates" / "laravel-rust-js-routes-core" / "assets" / "ziggy-js"
PROVENANCE_FILE = ASSETS_DIR / "PROVENANCE.json"

FILES: dict[str, str] = {
    "route.umd.js": "dist/route.umd.js",
    "index.js": "dist/index.js",
    "index.d.ts": "src/js/index.d.ts",
}


def load_upstream() -> dict[str, str]:
    data = tomllib.loads(PARITY_TOML.read_text(encoding="utf-8"))
    upstream = data["upstream"]
    return {
        "package": str(upstream["package"]),
        "version": str(upstream["version"]),
        "commit": str(upstream["commit"]),
        "license": str(upstream["license"]),
        "url": str(upstream["url"]).rstrip("/"),
    }


def sha256_bytes(content: bytes) -> str:
    return hashlib.sha256(content).hexdigest()


def read_from_source_dir(source_dir: Path) -> dict[str, bytes]:
    loaded: dict[str, bytes] = {}
    for dest_name, src_rel in FILES.items():
        src_path = source_dir / src_rel
        if not src_path.is_file():
            raise SystemExit(f"error: missing upstream file {src_path}")
        loaded[dest_name] = src_path.read_bytes()
    return loaded


def download_from_github(upstream: dict[str, str]) -> dict[str, bytes]:
    archive_url = f"{upstream['url']}/archive/{upstream['commit']}.tar.gz"
    req = urllib.request.Request(
        archive_url,
        headers={"User-Agent": "laravel-rust-js-routes-sync/1"},
    )
    with urllib.request.urlopen(req, timeout=60) as resp:
        raw = resp.read()

    loaded: dict[str, bytes] = {}
    with tarfile.open(fileobj=io.BytesIO(raw), mode="r:gz") as tf:
        members = {m.name: m for m in tf.getmembers() if m.isfile()}
        for dest_name, src_rel in FILES.items():
            matches = [name for name in members if name.endswith("/" + src_rel)]
            if len(matches) != 1:
                raise SystemExit(
                    f"error: expected 1 archive entry ending with /{src_rel}, found {matches}"
                )
            extracted = tf.extractfile(members[matches[0]])
            if extracted is None:
                raise SystemExit(f"error: failed to read {matches[0]} from archive")
            loaded[dest_name] = extracted.read()
    return loaded


def build_provenance(upstream: dict[str, str], loaded: dict[str, bytes]) -> dict[str, object]:
    file_entries: dict[str, dict[str, object]] = {}
    for dest_name in sorted(FILES):
        data = loaded[dest_name]
        file_entries[dest_name] = {
            "source": FILES[dest_name],
            "bytes": len(data),
            "sha256": sha256_bytes(data),
        }
    return {
        "upstream": upstream["package"],
        "npm_package": "ziggy-js",
        "version": upstream["version"],
        "commit": upstream["commit"],
        "license": upstream["license"],
        "repository": upstream["url"],
        "bundled_dependencies": [
            {
                "name": "qs-esm",
                "version": "8.0.2",
                "license": "BSD-3-Clause",
                "url": "https://www.npmjs.com/package/qs-esm",
            }
        ],
        "synced_by": "scripts/sync-ziggy-js.py",
        "files": file_entries,
    }


def write_assets(upstream: dict[str, str], loaded: dict[str, bytes]) -> None:
    ASSETS_DIR.mkdir(parents=True, exist_ok=True)
    for dest_name, data in loaded.items():
        (ASSETS_DIR / dest_name).write_bytes(data)
    provenance = build_provenance(upstream, loaded)
    PROVENANCE_FILE.write_text(
        json.dumps(provenance, indent=2, sort_keys=False) + "\n",
        encoding="utf-8",
    )
    print(f"Synced {len(loaded)} ziggy-js assets for {upstream['package']}@{upstream['version']} ({upstream['commit'][:12]})")


def check_assets(upstream: dict[str, str]) -> int:
    if not PROVENANCE_FILE.is_file():
        print(f"error: missing {PROVENANCE_FILE}", file=sys.stderr)
        return 1
    provenance = json.loads(PROVENANCE_FILE.read_text(encoding="utf-8"))
    for key in ("version", "commit", "license"):
        if provenance.get(key) != upstream[key]:
            print(
                f"error: PROVENANCE.json {key}={provenance.get(key)!r} != parity.toml {upstream[key]!r}",
                file=sys.stderr,
            )
            return 1
    files_meta = provenance.get("files", {})
    for dest_name, src_rel in FILES.items():
        asset_path = ASSETS_DIR / dest_name
        if not asset_path.is_file():
            print(f"error: missing asset {asset_path}", file=sys.stderr)
            return 1
        data = asset_path.read_bytes()
        expected = files_meta.get(dest_name, {})
        actual_sha = sha256_bytes(data)
        if expected.get("source") != src_rel or expected.get("sha256") != actual_sha or expected.get("bytes") != len(data):
            print(f"error: asset {dest_name} does not match PROVENANCE.json", file=sys.stderr)
            return 1
    print(f"OK: {len(FILES)} ziggy-js assets match {upstream['package']}@{upstream['version']}")
    return 0


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    group = parser.add_mutually_exclusive_group(required=True)
    group.add_argument("--source", type=Path, help="Local checkout of tightenco/ziggy at the pinned commit")
    group.add_argument("--download", action="store_true", help="Download pinned commit tarball from GitHub")
    group.add_argument("--check", action="store_true", help="Verify committed assets against PROVENANCE.json and parity.toml")
    args = parser.parse_args()

    upstream = load_upstream()
    if args.check:
        return check_assets(upstream)
    if args.source is not None:
        loaded = read_from_source_dir(args.source)
    else:
        loaded = download_from_github(upstream)
    write_assets(upstream, loaded)
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
