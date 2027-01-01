"""Bundle a locally built release binary and matching owner documentation."""
import argparse
import json
from hashlib import sha256
from pathlib import Path
import re
import stat
from zipfile import ZIP_DEFLATED, ZipFile, ZipInfo

from sbom import TRIPLES, sbom

ROOT = Path(__file__).resolve().parents[1]
ASSETS = ["README.md", "CHANGELOG.md", "docs/screenshots/conversation.png", "docs/screenshots/review-hidden.png",
          "docs/screenshots/review-revealed.png", "LICENSE", "AUTHORS", "ATTRIBUTION.md", "TRADEMARKS.md", "SECURITY.md",
          "examples/config.toml", "examples/verification.toml",
          "docs/install.md", "docs/rooms.md", "docs/sources.md", "docs/reviews.md",
          "docs/moderation.md", "docs/decisions.md", "docs/second-opinion.md",
          "docs/assignments.md", "docs/maintenance.md", "docs/update.md", "docs/data.md",
          "docs/mattermost/setup.md", "docs/mattermost/use.md", "docs/mattermost/projects.md",
          "docs/development/README.md", "docs/development/verification.md",
          "docs/development/verification-rooms.md", "docs/development/verification-mattermost.md",
          "docs/development/reader-trial.md", "docs/development/surface-parity.md",
          "docs/development/git-handover.md", "docs/development/release.md", "docs/release-signers",
          "skills/gladsheim-review/SKILL.md", "skills/gladsheim-ops/SKILL.md",
          "skills/gladsheim-ops/agents/openai.yaml", "Cargo.lock",
          "src/presets.toml", "docs/scope.md",
          "docs/examples/quota-decision.md", "scripts/demo.py", "scripts/rollout.sh",
          "scripts/check-windows-room.py", "scripts/reader-trial.py",
          "scripts/check-update.py", "scripts/verify-update.py", "integrations/mattermost/check-recovery.py",
          "integrations/mattermost/assignment.py", "integrations/mattermost/sources.py",
          "integrations/mattermost/fresh.py", "integrations/mattermost/steps.py", "integrations/mattermost/successor.py",
          "integrations/mattermost/README.md", "integrations/mattermost/bridge.py",
          "integrations/mattermost/texts.py", "integrations/mattermost/de.json",
          "integrations/mattermost/addressing.py", "integrations/mattermost/projects.py", "integrations/mattermost/transport.py", "integrations/mattermost/gladsheim-engine.service",
          "integrations/mattermost/gladsheim-mattermost.service", "GLOSSARY.md",
          *sorted(p.relative_to(ROOT).as_posix() for p in (ROOT/"docs/development/adr").glob("*.md"))]




def check_links(files):
    pages = {name: re.sub(r"(?ms)^ {0,3}```.*?^ {0,3}``` *$", "", body.decode())
             for name, body in files.items() if name.endswith(".md")}
    anchors = {}
    for name, body in pages.items():
        ids = anchors[name] = set()
        for heading in re.findall(r"^#{1,6} +(.+)", body, re.M):
            slug = re.sub(r"[^\w -]", "", heading.strip().lower()).replace(" ", "-")
            anchor = slug
            n = 0
            while anchor in ids:
                n += 1
                anchor = f"{slug}-{n}"
            ids.add(anchor)
    for name, body in pages.items():
        for link in re.findall(r"\]\(([^)]*)\)", body):
            if "://" in link:
                continue
            target, _, anchor = link.partition("#")
            ref = name
            if target:
                ref = ((ROOT / name).parent / target).resolve().relative_to(ROOT).as_posix()
                if not any(f == ref or f.startswith(ref + "/") for f in files):
                    raise ValueError(f"{name} links to missing asset {target}")
            if anchor and anchor not in anchors.get(ref, ()):
                raise ValueError(f"{name} links to missing heading {link}")


def package(binary, target, destination):
    name = "gladsheim.exe" if target.startswith("windows") else "gladsheim"
    data = binary.read_bytes()
    if target.startswith("windows"):
        assert_magic = data.startswith(b"MZ")
    elif target.startswith("macos"):
        assert_magic = data[:4] in (b"\xcf\xfa\xed\xfe", b"\xca\xfe\xba\xbe")
    else:
        assert_magic = data.startswith(b"\x7fELF")
    if not assert_magic:
        raise ValueError("unexpected binary format for target")
    files = {name: data, **{p: (ROOT/p).read_bytes() for p in ASSETS}}
    check_links(files)
    files["sbom.cdx.json"] = sbom(data, target)
    files["build.json"]=json.dumps({"target":target,"binary":sha256(data).hexdigest(),
                                    "protocol":28,"schema":16},sort_keys=True).encode()
    files["SHA256SUMS"] = "".join(
        f"{sha256(b).hexdigest()}  {p}\n" for p, b in files.items()).encode()
    output = destination/f"gladsheim-{target}.zip"
    with ZipFile(output, "x", ZIP_DEFLATED) as z:
        for path, content in files.items():
            entry = ZipInfo(path)
            entry.create_system = 3
            entry.external_attr = (stat.S_IFREG | (0o755 if path == name else 0o644)) << 16
            z.writestr(entry, content, compress_type=ZIP_DEFLATED)
    with ZipFile(output) as z:
        if z.namelist() != list(files) or any(z.read(p) != b for p, b in files.items()):
            raise ValueError("package verification failed")
    print(sha256(output.read_bytes()).hexdigest(), output.name)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binary", type=Path)
    parser.add_argument("target", choices=TRIPLES)
    parser.add_argument("destination", type=Path)
    args = parser.parse_args()
    package(args.binary, args.target, args.destination)
