"""Build, archive and exercise the native Audition CLI from the repository root."""
import hashlib
import json
import os
from pathlib import Path
import shutil
import subprocess
import tempfile


def output(*args):
    return subprocess.check_output(args, encoding="utf-8").strip()


def licenses(package):
    directory = Path(package["manifest_path"]).parent
    roots = [directory]
    if package["source"].startswith("git+"):
        # A Git workspace may license all its crates at the checkout root.
        checkout = next(p for p in (directory, *directory.parents) if (p / ".git").exists())
        if directory != checkout:
            roots.append(checkout)
    names = ("license", "licence", "notice", "copying", "copyright", "unlicense")
    files = [p for root in roots for p in sorted(root.iterdir())
             if p.is_file() and p.name.lower().startswith(names)]
    if not files:
        raise SystemExit(f"Missing dependency notices for {package['name']}")
    return files


def notices(packages, destination):
    with destination.open("wb") as stream:
        for package in sorted(packages, key=lambda p: (p["name"], p["version"])):
            if package["source"] is None:
                continue
            label = f"{package['name']} {package['version']} ({package['license']})"
            stream.write(f"{label}\n".encode())
            for path in licenses(package):
                stream.write(f"\n--- {path.name} ---\n".encode())
                stream.write(path.read_bytes())
                stream.write(b"\n\n")


def check(folder, binary, version):
    exe = folder / binary
    if output(exe, "--version") != f"audition {version}":
        raise SystemExit("Packaged CLI version does not match the workspace")
    run = subprocess.run([exe, "check", "examples/two-forms", "--target",
                          "examples/target.toml", "--json"], cwd=folder, capture_output=True)
    if run.returncode != 1:
        raise SystemExit(f"Unexpected example exit {run.returncode}: {run.stderr!r}")
    report = json.loads(run.stdout)
    codes = sorted(f["code"] for f in report["findings"])
    if codes != ["BONE001", "BONE003", "PHYS001"] or report["skipped"]:
        raise SystemExit(f"Unexpected example report: {report}")


def main():
    host = next(line.removeprefix("host: ") for line in output("rustc", "-vV").splitlines()
                if line.startswith("host: "))
    platform, binary, archive = {
        "x86_64-pc-windows-msvc": ("windows-x86_64", "audition.exe", "zip"),
        "x86_64-unknown-linux-gnu": ("linux-x86_64", "audition", "gztar"),
        "aarch64-apple-darwin": ("macos-aarch64", "audition", "gztar"),
    }[host]
    meta = json.loads(output("cargo", "metadata", "--locked", "--format-version=1",
                             "--filter-platform", host))
    root = Path(meta["workspace_root"])
    target = Path(meta["target_directory"])
    version = next(p["version"] for p in meta["packages"] if p["name"] == "audition-cli")
    cargo = Path(os.environ.get("CARGO_HOME", Path.home() / ".cargo")).absolute()
    # Cargo can record either spelling when its cache is a directory link.
    flags = [f"--remap-path-prefix={path}={label}" for directory, label in
             [(cargo, "cargo"), (root, "audition")]
             for path in dict.fromkeys((directory, directory.resolve()))]
    env = dict(os.environ, CARGO_ENCODED_RUSTFLAGS="\x1f".join(flags))
    subprocess.run(["cargo", "build", "--locked", "--release", "--target", host,
                    "-p", "audition-cli"], check=True, env=env)

    dist = target / "dist"
    dist.mkdir(exist_ok=True)
    name = f"audition-{version}-{platform}"
    with tempfile.TemporaryDirectory(dir=target) as scratch:
        folder = Path(scratch) / name
        folder.mkdir()
        shutil.copy2(target / host / "release" / binary, folder)
        shutil.copyfile(root / "LICENSE", folder / "LICENSE")
        shutil.copyfile(root / "tools/QUICKSTART.txt", folder / "QUICKSTART.txt")
        for path in ["examples/target.toml", "examples/two-forms/overtone.mod.toml",
                     "examples/two-forms/.overtone/export.toml"]:
            (folder / path).parent.mkdir(parents=True, exist_ok=True)
            shutil.copyfile(root / path, folder / path)
        rust = Path(output("rustc", "--print", "sysroot"))
        shutil.copy2(rust / "share/doc/rust/COPYRIGHT-library.html", folder)
        notices(meta["packages"], folder / "THIRD-PARTY.txt")
        path = Path(shutil.make_archive(str(dist / name), archive, scratch, name,
                                        owner="root", group="root"))
        extracted = Path(scratch) / "extracted"
        shutil.unpack_archive(path, extracted)
        check(extracted / name, binary, version)
    print(f"{hashlib.sha256(path.read_bytes()).hexdigest()}  {path.name}")


if __name__ == "__main__":
    main()
