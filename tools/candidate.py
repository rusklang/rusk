"""Build and verify a local Linux binary candidate."""
import argparse
import hashlib
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tarfile
import tomllib
from tempfile import TemporaryDirectory

from candidate_licenses import collect_notices

ROOT = Path(__file__).resolve().parents[1]
TARGET = "x86_64-unknown-linux-gnu"
CLI_SCRIPTS = ("native_cli.py", "native_api.py", "definition_checks.py")


def checkout(repository, revision, destination):
    subprocess.run(["git", "clone", "--quiet", "--local", "--no-hardlinks", "--no-checkout", repository, destination], check=True)
    subprocess.run(["git", "checkout", "--quiet", "--detach", revision], cwd=destination, check=True)
    if subprocess.check_output(["git", "rev-parse", "HEAD"], cwd=destination, text=True).strip() != revision:
        raise ValueError(f"wrong revision in {destination}")


def digest(file):
    with file.open("rb") as stream:
        return hashlib.file_digest(stream, "sha256").hexdigest()


def smoke(archive, work, stage, manifest, crumb=None):
    installed = work / "installed"
    with tarfile.open(archive) as tar:
        tar.extractall(installed, filter="data")
    staged_files = {p.relative_to(stage) for p in stage.rglob("*") if p.is_file()}
    extracted_files = {p.relative_to(installed) for p in installed.rglob("*") if p.is_file()}
    if staged_files != extracted_files or any(digest(stage / p) != digest(installed / p) for p in staged_files):
        raise ValueError("extracted package differs from staging")
    for name, info in manifest["compilers"].items():
        if digest(installed / name) != info["sha256"]:
            raise ValueError(f"binary checksum mismatch: {name}")
    if json.loads((installed / "candidate.json").read_text()) != manifest:
        raise ValueError("candidate manifest mismatch")

    project = work / "example"
    project.mkdir()
    env = os.environ.copy()

    def output(*command, data=b""):
        return subprocess.check_output(command, input=data, cwd=project, env=env, timeout=120)

    rusk = installed / "rusk"
    if output(rusk, "--version").decode().strip() != manifest["compilers"]["rusk"]["version"]:
        raise ValueError("unexpected compiler version")

    if crumb is not None:
        subprocess.run([sys.executable, work / "installed_crumb.py", rusk, crumb], cwd=project, check=True)

    for script in CLI_SCRIPTS:
        subprocess.run([sys.executable, work / script, rusk], cwd=project, env=env, check=True)

    source = project / "main.rusk"
    source.write_text("in a, b: Int; wt [a, b].sum();\n")
    output(rusk, "compile", source, "-o", "native")
    output(rusk, "transpile", source, "--target", "cpp", "-o", "submission.cpp")
    output(env.get("CXX") or "c++", "-std=c++20", "-O2", "submission.cpp", "-o", "submission")
    for name in ("native", "submission"):
        if output(project / name, data=b"17 25\n") != b"42\n":
            raise ValueError(f"wrong output for {name}")

    # Keep the installed-binary example tied to the published getting-started page.
    guide = (work / "index.md").read_text(encoding="utf-8")
    source.write_text(guide.split("```rusk\n", 1)[1].split("```", 1)[0])
    output(rusk, "compile", source, "-o", "array")
    if output(project / "array", data=b"4\n3 1 4 2\n") != b"10\n":
        raise ValueError("installed compiler failed the array input example")

    source.write_bytes(b'include "extra.rusk";\ninclude "extra.rusk";\nwt compiler_version(), compiler_source_url();\n'
                       b'wt compiler_revision()?!, compiler_modified()?!, extra;\n')
    extra = project / "extra.rusk"
    extra.write_bytes("let extra = 42;\r\n// 日本語 */ ".encode() + bytes([92, 32, 9]))
    native_info = manifest["compilers"]["rusk"]
    revision = native_info["revision"]
    version = native_info["version"].split()[-1]
    modified = native_info.get("modified", False)
    flag = "Yes" if modified else "No"
    expected = f'{version} {native_info["source_url"]}\n{revision} {flag} 42\n'.encode()
    output(rusk, "compile", source, "-o", "native")
    if output(project / "native") != expected:
        raise ValueError("native build information differs from the candidate manifest")
    sizes = []
    for flags in ([], ["--compact"]):
        cpp = output(rusk, "transpile", *flags, source, "--target", "cpp")
        header, body = cpp.split(b"\n// Generated C++\n", 1)
        prefix = b"// Rusk source JSON: "
        inputs = [json.loads(line[len(prefix):]) for line in header.splitlines() if line.startswith(prefix)]
        if inputs != [{"name": str(p), "text": p.read_bytes().decode()} for p in (source, extra)]:
            raise ValueError("submission does not preserve both exact source files once")
        if (f"// Revision: {revision}; modified: {str(modified).lower()}".encode() not in header.splitlines()
                or (b"\n//| " in header) != (not flags) or prefix in body):
            raise ValueError("submission provenance does not match build or compact mode")
        (project / "metadata.cpp").write_bytes(cpp)
        output(env.get("CXX") or "c++", "-std=c++20", "-O2", "metadata.cpp", "-o", "metadata")
        if output(project / "metadata") != expected:
            raise ValueError("C++ build information differs from the candidate manifest")
        sizes.append(len(cpp))
    if sizes[1] >= sizes[0]:
        raise ValueError("compact output was not shorter")



def build_candidate(output, offline, crumb=None, worktree=False):
    rust = subprocess.check_output(["rustc", "-vV"], text=True)
    if f"host: {TARGET}" not in rust.splitlines():
        raise ValueError(f"candidate requires a native {TARGET} toolchain")
    head = subprocess.check_output(["git", "rev-parse", "HEAD"], cwd=ROOT, text=True).strip()
    output.mkdir(parents=True, exist_ok=True)
    cargo_flags = ["--locked"] + (["--offline"] if offline else [])
    with TemporaryDirectory(prefix="rusk-build-") as temp, TemporaryDirectory(dir=output) as out:
        work, artifacts = Path(temp), Path(out)
        stage = work / "package"
        stage.mkdir()
        manifest = {"target": TARGET, "rustc": rust.strip(), "compilers": {}}
        name = "rusk"
        if worktree:
            src = ROOT
            modified = bool(subprocess.check_output(
                ["git", "status", "--porcelain", "--untracked-files=normal"], cwd=src))
        else:
            src = work / "rusk-source"
            checkout(ROOT, head, src)
        build = work / (name + "-target")
        subprocess.run(["cargo", "build", *cargo_flags, "--release", "--bin", "rusk",
                        "--target", TARGET, "--target-dir", build], cwd=src, check=True)
        binary = stage / name
        shutil.copy2(build / TARGET / "release/rusk", binary)
        version = subprocess.check_output([binary, "--version"], text=True).strip()
        package = tomllib.loads((src / "Cargo.toml").read_text())["package"]
        if version != f'{package["name"]} {package["version"]}':
            raise ValueError(f"unexpected version for {name}: {version}")
        manifest["compilers"][name] = {"revision": head, "version": version, "source_url": package["repository"], "sha256": digest(binary)}
        if worktree:
            manifest["compilers"]["rusk"]["modified"] = modified
        for name in ("LICENSE", "LICENSE-MIT-0"):
            shutil.copy2(src / name, stage / name)
        collect_notices(src, TARGET, cargo_flags, stage / "THIRD-PARTY-LICENSES")
        (stage / "candidate.json").write_text(json.dumps(manifest, indent=2) + "\n")
        archive = artifacts / "candidate.tar.gz"
        with tarfile.open(archive, "w:gz") as tar:
            for path in sorted(stage.iterdir()):
                tar.add(path, arcname=path.name)
        shutil.copy2(src / "docs/index.md", work / "index.md")
        for script in CLI_SCRIPTS:
            shutil.copy2(src / "tests" / script, work / script)
        if crumb is not None:
            shutil.copy2(src / "tests/installed_crumb.py", work / "installed_crumb.py")
        if not worktree:
            shutil.rmtree(work / "rusk-source")
        smoke(archive, work, stage, manifest, crumb)
        checksum = digest(archive)
        version = manifest["compilers"]["rusk"]["version"].split()[-1]
        suffix = "-dev" if worktree else ""
        name = f"rusk-{version}{suffix}-{TARGET}.tar.gz"
        sha = artifacts / "archive.sha256"
        sha.write_text(f"{checksum}  {name}\n")
        sha.replace(output / (name + ".sha256"))
        archive.replace(output / name)
        print(output / name)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--output", type=Path, default=ROOT / "target/candidates")
    parser.add_argument("--offline", action="store_true")
    parser.add_argument("--worktree", action="store_true", help="build a -dev archive from local files instead of HEAD")
    parser.add_argument("--crumb", type=Path, help="also verify the archive with this external Crumb binary")
    args = parser.parse_args()
    build_candidate(args.output.resolve(), args.offline, args.crumb.resolve() if args.crumb else None, args.worktree)


if __name__ == "__main__":
    main()
