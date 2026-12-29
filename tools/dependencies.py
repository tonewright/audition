"""Check the complete Cargo graph, including host tools, test and target dependencies."""
import json
import pathlib
import subprocess
import sys

ROOT = pathlib.Path(__file__).resolve().parents[1]
GIT = {
    "tessitura": {"dxgi-family"},
    "stave": set("""
        blake3-digest contained file-version stave-condition stave-controls stave-doc
        stave-intent stave-locale stave-piece-names stave-records stave-schema stave-table stave-wording
    """.split()),
    "tacet": {"fx-hash", "tacet"},
    "lexicon": {"key-chord", "texture-words"},
}
CRATES = set("""
    aho-corasick anstream anstyle anstyle-parse anstyle-query anstyle-wincon arrayvec
    bitflags blake3 cc cfg-if clap clap_builder clap_derive clap_lex colorchoice
    constant_time_eq cpufeatures equivalent errno fastrand find-msvc-tools getrandom
    hashbrown heck indexmap is_terminal_polyfill itoa libc linux-raw-sys memchr once_cell
    once_cell_polyfill proc-macro2 quote r-efi regex regex-automata regex-syntax rustix
    rustversion serde serde_core serde_derive serde_json serde_spanned shlex smallvec
    strsim syn tempfile tinyvec toml toml_datetime toml_parser toml_writer unicode-ident
    unicode-normalization utf8parse windows-link windows-sys winnow zmij
""".split())


def approved(name, source, features):
    if any("xxmi" in f.lower() for f in features):
        return False
    if source is None:
        return name in {"audition", "audition-cli", "audition-native"}
    if source == "registry+https://github.com/rust-lang/crates.io-index":
        return name in CRATES
    for repo, crates in GIT.items():
        if source.startswith(f"git+https://github.com/tonewright/{repo}?rev="):
            allowed = {"serde"} if name in {"key-chord", "tacet"} else set()
            return name in crates and set(features) <= allowed
    return False


def main():
    data = json.loads(subprocess.check_output(
        ["cargo", "metadata", "--format-version=1", "--all-features", "--locked"], cwd=ROOT
    ))
    features = {node["id"]: node["features"] for node in data["resolve"]["nodes"]}
    rejected = []
    packages = {p["id"]: p["name"] for p in data["packages"]}
    edges = {node["id"]: node["dependencies"] for node in data["resolve"]["nodes"]}
    waiting = [id for id, name in packages.items() if name == "audition-native"]
    seen = set()
    while waiting:
        current = waiting.pop()
        if current in seen:
            continue
        seen.add(current)
        if packages[current] == "key-chord":
            rejected.append("audition-native must remain independent of host keyboard features")
        waiting.extend(edges[current])
    stave_sources = {p["source"] for p in data["packages"] if p["name"] in GIT["stave"]}
    if len(stave_sources) != 1:
        sources = ", ".join(sorted(map(str, stave_sources))) or "none"
        sys.exit(f"Pin all Stave crates to one revision. Found {sources}")
    for package in data["packages"]:
        name, source = package["name"], package["source"]
        enabled = features[package["id"]]
        if not approved(name, source, enabled):
            rejected.append(f"{name} {source} {enabled}")
    if rejected:
        sys.exit("Unreviewed dependency or features:\n" + "\n".join(rejected))
    print(f"Checked {len(features)} packages. Native-only dependency boundary holds.")


if __name__ == "__main__":
    main()
