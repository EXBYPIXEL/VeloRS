#!/usr/bin/env python3
"""Fetch the pinned vanilla Java server jar from Mojang's official source.

Design (EXBY decision, 2026-12-18): velors downloads the full vanilla
bundle from Mojang's official source, uses it locally, and states this
officially at the bottom of the repository README. The bundle is
fetch-at-install and local-only: nothing downloaded here is ever
committed, pushed, or redistributed in the public repo (see
scripts/bundle_gitignore.py for the ignore entries and
scripts/bundle_install.py for the install-time wiring plan).

Route, all official Mojang endpoints, no mirrors:
  1. GET the version manifest (piston-meta.mojang.com, Mojang's own
     launcher metadata host; the same host research-lock.json already
     pins java-runtime manifests on).
  2. Pick the pinned version's entry, GET its version JSON.
  3. Read downloads.server {url, sha1, size}; refuse anything whose
     sha1/size differ from the pins below, so a republished or
     substituted jar can never slip in silently.
  4. Download to a temp file in the destination directory, verify
     sha1+size, then atomically rename into place. A jar already
     present and matching the pins is kept (no re-download).

Pins: Java 26.3, server jar 62,294,556 bytes,
sha1 33680f5f2ac32864d6d7cf5e56a705fdb3e05f4c (matches
horizon-rust/research-lock.json server_sha1 and the jar the parent
wave already downloaded and verified into .local-bundle/).

The bundler jar nests the real server jar at
META-INF/versions/26.3/server-26.3.jar; its data/minecraft/** tree
(10,449 data/ entries) is the datapack scripts/bundle_convert.py and
friends consume. Extraction is the converter's job, not this file's:
this slice only owns obtaining + verifying the outer jar.

Usage:
  bundle_fetch.py [--dest .local-bundle] [--version 26.3]
                  [--check] [--force] [--manifest-url URL]

--check verifies an existing jar against the pins without network.
Exit codes: 0 ok, 1 verification/mismatch, 2 network/usage error.
Stdlib only; no cargo, no Java needed for this slice.
"""
import argparse
import hashlib
import json
import os
import sys
import urllib.request

VERSION = "26.3"
SERVER_SHA1 = "33680f5f2ac32864d6d7cf5e56a705fdb3e05f4c"
SERVER_SIZE = 62_294_556
MANIFEST_URL = "https://piston-meta.mojang.com/mc/game/version_manifest_v2.json"
# Only Mojang's own hosts may serve the jar/version JSON. The manifest
# hands us URLs; pinning the host stops a tampered manifest from
# redirecting the download to a third party.
ALLOWED_HOSTS = ("piston-meta.mojang.com", "piston-data.mojang.com")


def sha1_of(path):
    h = hashlib.sha1()
    with open(path, "rb") as fh:
        for chunk in iter(lambda: fh.read(1 << 20), b""):
            h.update(chunk)
    return h.hexdigest()


def verify(path, sha1=SERVER_SHA1, size=SERVER_SIZE):
    """Return (ok, detail) for an on-disk jar against the pins."""
    if not os.path.isfile(path):
        return False, f"missing: {path}"
    actual_size = os.path.getsize(path)
    if actual_size != size:
        return False, f"size {actual_size} != pinned {size}: {path}"
    actual_sha1 = sha1_of(path)
    if actual_sha1 != sha1:
        return False, f"sha1 {actual_sha1} != pinned {sha1}: {path}"
    return True, f"ok: {path} ({size} bytes, sha1 {sha1})"


def _get_json(url):
    host = urllib.request.urlparse(url).hostname or ""
    if host not in ALLOWED_HOSTS:
        raise ValueError(f"refusing non-Mojang host: {host or url}")
    req = urllib.request.Request(url, headers={"User-Agent": "velors-bundle-fetch"})
    with urllib.request.urlopen(req, timeout=60) as resp:
        return json.loads(resp.read().decode("utf-8"))


def resolve_server_download(version, manifest_url=MANIFEST_URL):
    """Manifest -> version JSON -> downloads.server, pin-checked."""
    manifest = _get_json(manifest_url)
    entry = next((v for v in manifest.get("versions", []) if v.get("id") == version), None)
    if entry is None:
        raise ValueError(f"version {version} not in Mojang manifest")
    version_json = _get_json(entry["url"])
    server = (version_json.get("downloads") or {}).get("server") or {}
    url, sha1, size = server.get("url"), server.get("sha1"), server.get("size")
    if not url or sha1 != SERVER_SHA1 or size != SERVER_SIZE:
        raise ValueError(
            f"manifest server download does not match pins: "
            f"sha1={sha1} size={size} (pinned {SERVER_SHA1}/{SERVER_SIZE})"
        )
    host = urllib.request.urlparse(url).hostname or ""
    if host not in ALLOWED_HOSTS:
        raise ValueError(f"refusing non-Mojang download host: {host}")
    return url


def fetch(dest_dir, version=VERSION, force=False, manifest_url=MANIFEST_URL):
    os.makedirs(dest_dir, exist_ok=True)
    dest = os.path.join(dest_dir, f"server-{version}.jar")
    ok, detail = verify(dest)
    if ok and not force:
        print(detail + " (already present, not re-downloading)")
        return dest
    url = resolve_server_download(version, manifest_url)
    tmp = dest + ".part"
    req = urllib.request.Request(url, headers={"User-Agent": "velors-bundle-fetch"})
    h = hashlib.sha1()
    written = 0
    with urllib.request.urlopen(req, timeout=300) as resp, open(tmp, "wb") as out:
        for chunk in iter(lambda: resp.read(1 << 20), b""):
            out.write(chunk)
            h.update(chunk)
            written += len(chunk)
    if written != SERVER_SIZE or h.hexdigest() != SERVER_SHA1:
        os.unlink(tmp)
        raise ValueError(
            f"downloaded jar failed pins: size={written} sha1={h.hexdigest()}"
        )
    os.replace(tmp, dest)  # atomic; a partial jar never looks complete
    print(f"fetched {dest} ({written} bytes, sha1 verified)")
    return dest


def main(argv=None):
    ap = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    ap.add_argument("--dest", default=".local-bundle",
                    help="local-only bundle dir (gitignored; never committed)")
    ap.add_argument("--version", default=VERSION)
    ap.add_argument("--manifest-url", default=MANIFEST_URL)
    ap.add_argument("--check", action="store_true",
                    help="verify existing jar against pins, no network")
    ap.add_argument("--force", action="store_true", help="re-download even if present")
    args = ap.parse_args(argv)
    if args.version != VERSION:
        print(f"only pinned version {VERSION} is supported (pins are per-version)",
              file=sys.stderr)
        return 2
    dest = os.path.join(args.dest, f"server-{args.version}.jar")
    try:
        if args.check:
            ok, detail = verify(dest)
            print(detail)
            return 0 if ok else 1
        fetch(args.dest, args.version, args.force, args.manifest_url)
        return 0
    except Exception as exc:  # network, pin mismatch, IO: all fatal, none silent
        print(f"bundle_fetch: {exc}", file=sys.stderr)
        return 2


if __name__ == "__main__":
    sys.exit(main())
