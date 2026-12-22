"""Write a CycloneDX 1.5 software bill of materials for a built Gladsheim binary."""
import argparse
from hashlib import sha256
import json
from pathlib import Path
import re
import subprocess
import tomllib
from urllib.parse import quote

ROOT = Path(__file__).resolve().parents[1]
TRIPLES = {"linux-x86_64-musl": "x86_64-unknown-linux-musl",
           "nixos-x86_64": "x86_64-unknown-linux-gnu",
           "macos-arm64": "aarch64-apple-darwin",
           "windows-x86_64": "x86_64-pc-windows-msvc"}


def run(*command):
    return subprocess.run(command, cwd=ROOT, check=True, capture_output=True,
                          text=True, encoding="utf-8").stdout


def commit():
    try:
        return run("git", "describe", "--always", "--dirty", "--abbrev=40", "--exclude=*").strip()
    except (OSError, subprocess.CalledProcessError):
        return "unknown"  # A source archive has no Git history.


def purl(package):
    return f"pkg:cargo/{package['name']}@{quote(package['version'], safe='.-_~')}"


def component(package, checksums):
    item = {"type": "library", "bom-ref": purl(package), "name": package["name"],
            "version": package["version"], "purl": purl(package)}
    if package["license"]:
        # Old manifests separate alternatives with a slash, which is no SPDX operator.
        item["licenses"] = [{"expression": re.sub(r"\s*/\s*", " OR ", package["license"])}]
    digest = checksums.get((package["name"], package["version"], package["source"]))
    if digest:
        item["hashes"] = [{"alg": "SHA-256", "content": digest}]
    elif package["source"]:
        raise ValueError(f"no checksum for {package['name']} {package['version']}")
    if package["repository"]:
        item["externalReferences"] = [{"type": "vcs", "url": package["repository"]}]
    return item


def sbom(binary, target):
    """Describe what Cargo resolves for the target. Same input, same bytes."""
    triple = TRIPLES[target]
    meta = json.loads(run("cargo", "metadata", "--locked", "--format-version=1",
                          f"--filter-platform={triple}"))
    lock = (ROOT/"Cargo.lock").read_bytes()
    checksums = {(p["name"], p["version"], p.get("source")): p.get("checksum")
                 for p in tomllib.loads(lock.decode())["package"]}
    packages = {p["id"]: p for p in meta["packages"]}
    nodes = {n["id"]: n for n in meta["resolve"]["nodes"]}
    root, = (p["id"] for p in packages.values() if p["name"] == "gladsheim" and not p["source"])

    def reach(kinds):
        seen, queue = set(), [root]
        while queue:
            ref = queue.pop()
            if ref not in seen:
                seen.add(ref)
                queue += [d["pkg"] for d in nodes[ref]["deps"]
                          if any(k["kind"] in kinds for k in d["dep_kinds"])]
        return seen

    linked, everything = reach({None}), reach({None, "build"})
    components, graph = [], []
    for ref in everything:
        package = packages[ref]
        depends = {purl(packages[d["pkg"]]) for d in nodes[ref]["deps"]
                   if any(k["kind"] in (None, "build") for k in d["dep_kinds"])}
        if package["name"] == "libsqlite3-sys":
            # The bundled C library is compiled in. Cargo does not know it as a package.
            header = Path(package["manifest_path"]).parent/"sqlite3/sqlite3.h"
            version = re.search(r'^#define SQLITE_VERSION\s+"([0-9.]+)"',
                                header.read_text(encoding="utf-8"), re.M)[1]
            sqlite = f"pkg:generic/sqlite@{version}"
            components.append({"type": "library", "bom-ref": sqlite, "name": "sqlite",
                               "version": version, "scope": "required",
                               "licenses": [{"expression": "blessing"}],
                               "cpe": f"cpe:2.3:a:sqlite:sqlite:{version}:*:*:*:*:*:*:*",
                               "purl": sqlite})
            graph.append({"ref": sqlite, "dependsOn": []})
            depends.add(sqlite)
        graph.append({"ref": purl(package), "dependsOn": sorted(depends)})
        if ref != root:
            components.append(component(package, checksums) | {
                "scope": "required" if ref in linked else "excluded"})
    main = component(packages[root], checksums) | {
        "type": "application",
        "hashes": [{"alg": "SHA-256", "content": sha256(binary).hexdigest()}],
        "properties": [{"name": f"gladsheim:{k}", "value": v} for k, v in (
            ("commit", commit()), ("lock_sha256", sha256(lock).hexdigest()),
            ("rust_target", triple), ("target", target))]}
    return (json.dumps({"$schema": "http://cyclonedx.org/schema/bom-1.5.schema.json",
                        "bomFormat": "CycloneDX", "specVersion": "1.5", "version": 1,
                        "metadata": {"component": main},
                        "components": sorted(components, key=lambda c: c["bom-ref"]),
                        "dependencies": sorted(graph, key=lambda d: d["ref"])},
                       indent=1, sort_keys=True, ensure_ascii=False)+"\n").encode()


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binary", type=Path)
    parser.add_argument("target", choices=TRIPLES)
    parser.add_argument("output", type=Path)
    args = parser.parse_args()
    args.output.write_bytes(sbom(args.binary.read_bytes(), args.target))
