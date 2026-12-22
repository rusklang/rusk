"""Pin the reference used by Rusk 0.3 release and performance checks."""
import hashlib
import io
from pathlib import Path
import subprocess
import tarfile
import tomllib

ROOT = Path(__file__).resolve().parents[1]
VERSION = "0.2.4"
REVISION = "ce4ff166ea953368068e99e4daa7af39410dce1f"
BINARY = "ea0257cc890703a4fd05fc5c6f932071f00dcb2d3466b514e93c47e422788d88"
PUBLISHED = ROOT / f"target/published-{VERSION}/rusk"
CANDIDATE = tomllib.loads((ROOT / "Cargo.toml").read_text())["package"]["version"]


def verify_source():
    commit = subprocess.check_output(
        ["git", "rev-parse", f"v{VERSION}^{{commit}}"], cwd=ROOT, text=True
    ).strip()
    if commit != REVISION:
        raise ValueError(f"v{VERSION} source revision mismatch: {commit}")


def verify_compilers(baseline, candidate):
    if hashlib.sha256(baseline.read_bytes()).hexdigest() != BINARY:
        raise ValueError(f"expected the published Linux x86-64 Rusk {VERSION} executable")
    if hashlib.sha256(candidate.read_bytes()).hexdigest() == BINARY:
        raise ValueError("candidate executable is identical to the baseline")
    for path, version in [(baseline, VERSION), (candidate, CANDIDATE)]:
        actual = subprocess.check_output([path, "--version"], timeout=15, text=True).strip()
        if actual != f"rusk {version}":
            raise ValueError(f"{path}: expected rusk {version}, got {actual}")


def extract_source(work):
    verify_source()
    archive = subprocess.check_output(["git", "archive", REVISION], cwd=ROOT)
    with tarfile.open(fileobj=io.BytesIO(archive)) as source:
        source.extractall(work, filter="data")
