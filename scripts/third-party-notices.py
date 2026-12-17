#!/usr/bin/env python3
"""Maintain THIRD_PARTY_NOTICES.md and collect complete release licence texts.

Usage:
    python3 scripts/third-party-notices.py
        Regenerate the generated Rust crate section of THIRD_PARTY_NOTICES.md
        and refresh packaging/licenses/NotoSansSC-OFL.txt from Cargo.lock.

    python3 scripts/third-party-notices.py --check [--texts <dir>]
        Verify THIRD_PARTY_NOTICES.md and packaging/licenses/NotoSansSC-OFL.txt
        are up to date and every linked crate has a licence expression. When
        --texts <dir> is given, also stage LICENSE, LICENSE-MIT, libvpx-BSD.txt
        and <dir>/rust-crates.txt, failing if any crate lacks licence text.

    python3 scripts/third-party-notices.py --bundle <out-file> [--target <triple>] [--staged <dir>]
        Collect all complete redistribution licence texts (project, QuickJS,
        fonts, built-in skins, packaging/licenses, optional --staged extras, and
        rust-crates.txt for --target) into a single THIRD_PARTY_LICENSES.txt.

All metadata comes from `cargo metadata --offline` (no network). Output depends
only on Cargo.lock and crate manifests, so runs are byte-for-byte deterministic.
"""

from __future__ import annotations

import argparse
import json
import re
import shutil
import subprocess
import sys
from dataclasses import dataclass
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
NOTICES_PATH = ROOT / "THIRD_PARTY_NOTICES.md"
OFL_PATH = ROOT / "packaging/licenses/NotoSansSC-OFL.txt"
EXTRA_DIR = ROOT / "packaging/crate-licenses"

DEFAULT_TARGET = "x86_64-pc-windows-msvc"
DEFAULT_PACKAGE = "nanatype"
DEFAULT_PRODUCT = "NanaType"

BEGIN_MARKER = "<!-- BEGIN generated: scripts/third-party-notices.py -->"
LEGACY_BEGIN_MARKER = "<!-- BEGIN generated: scripts/third-party-notices.ps1 -->"
END_MARKER = "<!-- END generated -->"

LICENCE_FILE_RE = re.compile(
    r"^(LICEN[CS]E|COPYING|COPYRIGHT|NOTICE|UNLICENSE|THIRD_PARTY_NOTICES)"
)

# Licence terms that carry no crate-specific copyright/text requirement.
TEXT_FREE = {
    "Apache-2.0",
    "Apache-2.0 WITH LLVM-exception",
    "BSL-1.0",
    "Unlicense",
    "CC0-1.0",
}

SKIN_LICENCE_PATTERNS = (
    "love_letter/ARPHICPL.TXT",
    "love_letter/APL-*.txt",
    "love_letter/COPYING",
    "love_letter/SOURCES.txt",
    "ink/ART-LICENSE.txt",
)


@dataclass(frozen=True)
class CrateInfo:
    crate_id: str
    name: str
    version: str
    license: str
    repository: str
    directory: Path


def read_lf(path: Path) -> str:
    return path.read_text(encoding="utf-8").replace("\r\n", "\n")


def write_lf(path: Path, text: str) -> None:
    path.parent.mkdir(parents=True, exist_ok=True)
    with path.open("w", encoding="utf-8", newline="\n") as fh:
        fh.write(text)


def repository_url(pkg: dict) -> str:
    repo = pkg.get("repository")
    if repo:
        return re.sub(r"\.git$", "", repo.rstrip("/"))
    source = pkg.get("source") or ""
    if source.startswith("git+"):
        url = source[len("git+") :]
        return re.sub(r"[?#].*$", "", url)
    homepage = pkg.get("homepage")
    if homepage:
        return homepage.rstrip("/")
    return f"https://crates.io/crates/{pkg['name']}"


def normalize_license(expr: str) -> str:
    """Normalize plain OR-only expressions into deterministic ordinal order."""
    expr = re.sub(r"\s+", " ", expr.replace("/", " OR ")).strip()
    if re.search(r"[()]| AND | WITH ", expr):
        return expr
    terms = sorted(t.strip() for t in expr.split(" OR "))
    return " OR ".join(terms)


def collect_crates(target: str, package: str = DEFAULT_PACKAGE) -> list[CrateInfo]:
    """Return deduplicated non-workspace normal dependencies linked into `package`."""
    try:
        raw = subprocess.check_output(
            [
                "cargo",
                "metadata",
                "--format-version",
                "1",
                "--offline",
                "--filter-platform",
                target,
                "--manifest-path",
                str(ROOT / "Cargo.toml"),
            ],
            text=True,
            encoding="utf-8",
        )
    except subprocess.CalledProcessError as exc:
        sys.exit(f"cargo metadata failed with exit code {exc.returncode}")

    meta = json.loads(raw)
    packages = {p["id"]: p for p in meta["packages"]}
    nodes = {n["id"]: n for n in meta["resolve"]["nodes"]}
    workspace = set(meta["workspace_members"])

    app_id = next(
        (mid for mid in workspace if packages[mid]["name"] == package), None
    )
    if app_id is None:
        sys.exit(f"Workspace member not found: {package}")

    # Walk normal dependencies only: build-script and dev-dependencies are not linked.
    seen: set[str] = set()
    queue = [app_id]
    while queue:
        pkg_id = queue.pop()
        if pkg_id in seen:
            continue
        seen.add(pkg_id)
        for dep in nodes[pkg_id]["deps"]:
            if any(kind["kind"] is None for kind in dep["dep_kinds"]):
                queue.append(dep["pkg"])

    unlicensed: list[str] = []
    deduped: list[CrateInfo] = []
    listed: set[tuple[str, str, str, str]] = set()
    for pkg_id in seen - workspace:
        p = packages[pkg_id]
        raw_license = p.get("license")
        if not raw_license:
            unlicensed.append(f"{p['name']} {p['version']}")
            continue
        lic = normalize_license(raw_license)
        repo = repository_url(p)
        key = (p["name"], p["version"], lic, repo)
        if key not in listed:
            listed.add(key)
            deduped.append(
                CrateInfo(
                    crate_id=pkg_id,
                    name=p["name"],
                    version=p["version"],
                    license=lic,
                    repository=repo,
                    directory=Path(p["manifest_path"]).parent,
                )
            )

    if unlicensed:
        unlicensed.sort()
        sys.exit(
            "No licence expression in Cargo metadata for: " + ", ".join(unlicensed)
        )

    deduped.sort(key=lambda c: (c.license, c.name, c.version))
    return deduped


def render_notices_section(crates: list[CrateInfo], target: str) -> str:
    lines = [
        BEGIN_MARKER,
        "",
        "## Rust crates",
        "",
        f"The {len(crates)} crates below are compiled into `nanatype.exe` (Windows, `{target}`), as",
        "locked in `Cargo.lock`; NanaType's own crates are left out. Each crate's",
        "licence files ship in the `rust-crates.txt` section of `THIRD_PARTY_LICENSES.txt`.",
    ]
    counts: dict[str, int] = {}
    for c in crates:
        counts[c.license] = counts.get(c.license, 0) + 1

    group: str | None = None
    for c in crates:
        if c.license != group:
            group = c.license
            lines.extend(["", f"### {group} ({counts[group]})", ""])
        lines.append(f"- {c.name} {c.version} — <{c.repository}>")

    lines.extend(["", END_MARKER])
    return "\n".join(lines)


def find_ofl_source(crates: list[CrateInfo]) -> Path:
    # NanaUI moved the font from nana-ui to nana-ui-core; check both.
    for crate_name in ("nana-ui-core", "nana-ui"):
        for c in crates:
            if c.name == crate_name:
                candidate = c.directory / "assets/fonts/OFL.txt"
                if candidate.is_file():
                    return candidate
    sys.exit("Missing assets/fonts/OFL.txt in the nana-ui-core and nana-ui checkouts")


def sync_notices(crates: list[CrateInfo], target: str, check: bool) -> None:
    current = read_lf(NOTICES_PATH)
    start = current.find(BEGIN_MARKER)
    if start < 0:
        start = current.find(LEGACY_BEGIN_MARKER)
    stop = current.find(END_MARKER)
    if start < 0 or stop < start:
        sys.exit("THIRD_PARTY_NOTICES.md has no generated section markers")

    generated = render_notices_section(crates, target)
    updated = current[:start] + generated + current[stop + len(END_MARKER) :]
    ofl_text = read_lf(find_ofl_source(crates))

    if check:
        stale: list[str] = []
        if updated != current:
            stale.append("THIRD_PARTY_NOTICES.md")
        have_ofl = read_lf(OFL_PATH) if OFL_PATH.is_file() else ""
        if ofl_text != have_ofl:
            stale.append("packaging/licenses/NotoSansSC-OFL.txt")
        if stale:
            sys.exit(
                f"Out of date: {', '.join(stale)}. Run python3 scripts/third-party-notices.py"
            )
        print(f"Third-party notices are up to date ({len(crates)} crates, all licensed).")
    else:
        write_lf(NOTICES_PATH, updated)
        write_lf(OFL_PATH, ofl_text)
        print(f"Wrote THIRD_PARTY_NOTICES.md ({len(crates)} crates) and {OFL_PATH}")


def render_rust_crates_txt(
    crates: list[CrateInfo], target: str, product: str = DEFAULT_PRODUCT
) -> tuple[str, int]:
    """Collect each crate's licence files, writing identical texts once."""
    by_name = sorted(crates, key=lambda c: (c.name, c.version))
    extra = json.loads(read_lf(EXTRA_DIR / "crates.json"))
    by_text: dict[str, list[str]] = {}
    gaps: list[str] = []

    for c in by_name:
        files: list[tuple[str, Path]] = [
            (f.name, f)
            for f in sorted(
                (
                    f
                    for f in c.directory.iterdir()
                    if f.is_file() and LICENCE_FILE_RE.match(f.name)
                ),
                key=lambda f: [ord(ch) for ch in f.name],
            )
        ]
        more = extra.get(c.name, {})
        files.extend((rel, c.directory / rel) for rel in more.get("crate", []) if rel)
        files.extend(
            (f"packaging/crate-licenses/{rel}", EXTRA_DIR / rel)
            for rel in more.get("upstream", [])
            if rel
        )
        for label, path in files:
            if not path.is_file():
                sys.exit(
                    f"packaging/crate-licenses/crates.json names a missing file for "
                    f"{c.name} {c.version}: {label}"
                )

        if not files:
            terms = (t.strip() for t in c.license.split(" OR "))
            if not any(t in TEXT_FREE for t in terms):
                gaps.append(f"{c.name} {c.version} ({c.license})")
            key = f"(no licence file in the package; licence expression: {c.license})"
            by_text.setdefault(key, []).append(f"{c.name} {c.version}")
            continue

        for label, path in files:
            text = read_lf(path).strip()
            by_text.setdefault(text, []).append(f"{c.name} {c.version} ({label})")

    if gaps:
        sys.exit(
            f"No licence text for: {', '.join(gaps)}. Add it to packaging/crate-licenses/crates.json"
        )

    out = [
        f"Licence files of the Rust crates compiled into {product} ({target}).",
        "Generated by scripts/third-party-notices.py from Cargo.lock.",
    ]
    for text, users in by_text.items():
        out.extend(["", "=" * 78, "Used by: " + ", ".join(users), "-" * 78, text])
    return "\n".join(out) + "\n", len(by_text)


def write_texts_dir(crates: list[CrateInfo], target: str, texts_dir: Path) -> None:
    texts_dir.mkdir(parents=True, exist_ok=True)
    for src_rel, dst_name in (
        ("LICENSE", "LICENSE"),
        ("LICENSE-MIT", "LICENSE-MIT"),
        ("packaging/licenses/libvpx-BSD.txt", "libvpx-BSD.txt"),
    ):
        shutil.copyfile(ROOT / src_rel, texts_dir / dst_name)

    body, distinct = render_rust_crates_txt(crates, target)
    out_file = texts_dir / "rust-crates.txt"
    write_lf(out_file, body)
    print(f"Wrote {out_file} ({distinct} distinct texts)")


def write_bundle(
    crates: list[CrateInfo],
    target: str,
    destination: Path,
    staged: Path | None = None,
    product: str = DEFAULT_PRODUCT,
) -> None:
    destination = destination.resolve()
    sections: dict[str, str] = {}

    def add(name: str, text: str, category: str) -> None:
        if name in sections:
            if sections[name] == text:
                return
            name = f"{category}/{name}"
        if name in sections:
            sys.exit(f"Duplicate licence section: {name}")
        sections[name] = text

    for name in ("LICENSE", "LICENSE-MIT", "THIRD_PARTY_NOTICES.md"):
        add(name, read_lf(ROOT / name), "project")
    for name in ("QUICKJS-LICENSE",):
        add(name, read_lf(ROOT / "crates/plugins/runtime" / name), "plugins")
    for path in sorted((ROOT / "crates/skin/fonts").glob("*.LICENSE.txt")):
        add(path.name, read_lf(path), "fonts")

    builtin = ROOT / "crates/skin/builtin"
    for pattern in SKIN_LICENCE_PATTERNS:
        files = sorted(builtin.glob(pattern))
        if not files:
            sys.exit(f"Missing built-in skin licence: {pattern}")
        for path in files:
            add("skins/" + path.relative_to(builtin).as_posix(), read_lf(path), "skins")

    folders = [ROOT / "packaging/licenses"]
    if staged is not None and staged.is_dir():
        folders.append(staged)
    for folder in folders:
        if not folder.is_dir():
            continue
        for path in sorted(folder.rglob("*")):
            if not path.is_file() or path.resolve() == destination:
                continue
            name = path.relative_to(folder).as_posix()
            add(name, read_lf(path), "packaging")

    if "rust-crates.txt" not in sections:
        body, _ = render_rust_crates_txt(crates, target, product)
        add("rust-crates.txt", body, "packaging")

    lines = [
        f"{product} redistribution licences and notices",
        "Every named section below retains the complete source text.",
        "",
    ]
    for name, body in sections.items():
        lines.extend([f"===== BEGIN {name} =====", body, f"===== END {name} =====", ""])

    write_lf(destination, "\n".join(lines) + "\n")
    print(f"Collected {len(sections)} complete licence sections into {destination}")


def parse_args(argv: list[str]) -> argparse.Namespace:
    parser = argparse.ArgumentParser(
        description="Maintain THIRD_PARTY_NOTICES.md and collect complete release licence texts."
    )
    parser.add_argument(
        "--check",
        action="store_true",
        help="Verify THIRD_PARTY_NOTICES.md and NotoSansSC-OFL.txt are up to date without modifying them.",
    )
    parser.add_argument(
        "--target",
        default=DEFAULT_TARGET,
        help=f"Cargo target triple to inspect (default: {DEFAULT_TARGET}).",
    )
    parser.add_argument(
        "--texts",
        type=Path,
        help="Write staged licence files and rust-crates.txt into this directory.",
    )
    parser.add_argument(
        "--staged",
        type=Path,
        help="Additional directory of staged licence files (e.g. dxc/) to include in --bundle.",
    )
    parser.add_argument(
        "--bundle",
        type=Path,
        help="Write the combined THIRD_PARTY_LICENSES.txt bundle to this path.",
    )
    return parser.parse_args(argv)


def main(argv: list[str] | None = None) -> None:
    args = parse_args(sys.argv[1:] if argv is None else argv)
    crates = collect_crates(args.target)

    # Sync or check THIRD_PARTY_NOTICES.md unless only bundling a release file.
    if args.check or args.bundle is None:
        sync_notices(crates, args.target, check=args.check)
    if args.texts is not None:
        write_texts_dir(crates, args.target, args.texts)
    if args.bundle is not None:
        write_bundle(crates, args.target, args.bundle, staged=args.staged)


if __name__ == "__main__":
    main()
