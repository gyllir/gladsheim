"""Verify a private Gladsheim build with an independently installed signer list."""
import argparse
import hashlib
import io
import json
from pathlib import Path
import re
import stat
import subprocess
from zipfile import ZipFile


def verify(archive, signers, target, signature=None):
    raw = archive.read_bytes()
    signature = signature or Path(str(archive)+".sig")
    # Verify precisely the bytes we then parse. Never fetch trust material from the ZIP.
    check = subprocess.run(["ssh-keygen", "-Y", "verify", "-I", "gladsheim-build",
                            "-n", "gladsheim-zip", "-f", str(signers.resolve()),
                            "-s", str(signature.resolve())], input=raw,
                           capture_output=True, timeout=30)
    if check.returncode:
        raise ValueError("untrusted build or damaged archive")
    with ZipFile(io.BytesIO(raw)) as z:
        if sum(item.file_size for item in z.infolist()) > 256*1024*1024:
            raise ValueError("archive exceeds the pilot limit")
        names = set()
        for item in z.infolist():
            name = item.filename
            if (not stat.S_ISREG(item.external_attr >> 16) or name.casefold() in names
                    or any(not re.fullmatch(r"[a-zA-Z0-9_-][a-zA-Z0-9_.-]*",part)
                           or part.endswith(".") for part in name.split("/"))):
                raise ValueError("unexpected path in ZIP")
            names.add(name.casefold())
        expected = "".join(f"{hashlib.sha256(z.read(p)).hexdigest()}  {p}\n"
                           for p in z.namelist() if p != "SHA256SUMS")
        if z.read("SHA256SUMS") != expected.encode():
            raise ValueError("incomplete or inconsistent checksums")
        info = json.loads(z.read("build.json"))
        if info["target"] != target:
            raise ValueError("artifact targets a different system")
        binary = "gladsheim.exe" if target=="windows-x86_64" else "gladsheim"
        if info["binary"] != hashlib.sha256(z.read(binary)).hexdigest():
            raise ValueError("wrong binary digest")
    return dict(info, archive_sha256=hashlib.sha256(raw).hexdigest())


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("archive",type=Path)
    parser.add_argument("signers",type=Path)
    parser.add_argument("target")
    parser.add_argument("--signature",type=Path)
    args = parser.parse_args()
    print(json.dumps(verify(args.archive,args.signers,args.target,args.signature),indent=2))
