#!/usr/bin/env python3
"""Writes THIRD-PARTY-NOTICES.txt: every crate that ends up in the released
programs, on any platform, with its licence and the licence texts it ships.

    python3 scripts/third_party_notices.py          # rewrite the file
    python3 scripts/third_party_notices.py --check  # fail if it is out of date

Also fails if a dependency uses a licence that is not on the allow list, so a
new copyleft dependency cannot slip in unnoticed.
"""
import hashlib, json, os, re, subprocess, sys

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
OUT = os.path.join(ROOT, "THIRD-PARTY-NOTICES.txt")
OURS = {"converter", "converter-app"}
# Permissive licences, plus MPL-2.0 (file-level copyleft; used unmodified, see COMPLIANCE.md).
ALLOWED = {
    "MIT", "MIT-0", "Apache-2.0", "BSD-2-Clause", "BSD-3-Clause", "0BSD", "ISC", "Zlib",
    "Unicode-3.0", "Unlicense", "CC0-1.0", "BSL-1.0", "MPL-2.0",
}


def licence_ok(expr):
    """True if every AND-part of the SPDX expression offers an allowed licence."""
    expr = expr.replace("/", " OR ")
    for part in re.split(r"\bAND\b", expr):
        names = re.findall(r"[A-Za-z0-9.\-]+", re.sub(r"\b(OR|WITH)\b", " ", part))
        if not any(n in ALLOWED for n in names):
            return False
    return True


def main():
    meta = json.loads(subprocess.check_output(
        ["cargo", "metadata", "--format-version", "1", "--locked"], cwd=ROOT))
    # Only what the programs link: follow normal and build edges from our crates.
    nodes = {n["id"]: n for n in meta["resolve"]["nodes"]}
    by_id = {p["id"]: p for p in meta["packages"]}
    seen, stack = set(), [p["id"] for p in meta["packages"] if p["name"] in OURS]
    while stack:
        pid = stack.pop()
        if pid in seen:
            continue
        seen.add(pid)
        for dep in nodes[pid]["deps"]:
            if any(k.get("kind") != "dev" for k in dep["dep_kinds"]):
                stack.append(dep["pkg"])
    crates = sorted((by_id[i] for i in seen if by_id[i]["name"] not in OURS), key=lambda p: (p["name"], p["version"]))

    bad = [f'{p["name"]} {p["version"]}: {p.get("license")}' for p in crates if not licence_ok(p.get("license") or "")]
    if bad:
        sys.exit("Dependencies with a licence that is not on the allow list:\n  " + "\n  ".join(bad))

    texts, order = {}, []
    lines = [
        "THIRD-PARTY NOTICES",
        "",
        "This software includes the open-source components listed below.",
        "Each entry names the component, its licence and where its source code",
        "can be obtained. The licence texts follow the list.",
        "",
    ]
    for p in crates:
        folder = os.path.dirname(p["manifest_path"])
        refs = []
        for name in sorted(os.listdir(folder)):
            if re.match(r"(?i)^(licen[cs]e|copying|notice|unlicense)", name) and os.path.isfile(os.path.join(folder, name)):
                text = open(os.path.join(folder, name), encoding="utf-8", errors="replace").read().replace("\r\n", "\n").strip()
                key = hashlib.sha256(text.encode()).hexdigest()[:12]
                if key not in texts:
                    texts[key] = text
                    order.append(key)
                refs.append(key)
        source = p.get("repository") or f'https://crates.io/crates/{p["name"]}'
        lines.append(f'{p["name"]} {p["version"]}')
        lines.append(f'    Licence: {p["license"]}')
        lines.append(f'    Source:  {source}')
        lines.append(f'    Texts:   {", ".join(refs) if refs else "see the source repository"}')
    lines += ["", "=" * 78, "LICENCE TEXTS", "=" * 78]
    for key in order:
        lines += ["", f"----- {key} " + "-" * 59, "", texts[key]]
    result = "\n".join(lines) + "\n"

    if "--check" in sys.argv:
        current = open(OUT, encoding="utf-8").read() if os.path.exists(OUT) else ""
        if current != result:
            sys.exit("THIRD-PARTY-NOTICES.txt is out of date. Run: python3 scripts/third_party_notices.py")
        print(f"THIRD-PARTY-NOTICES.txt is up to date ({len(crates)} components).")
    else:
        open(OUT, "w", encoding="utf-8").write(result)
        print(f"Wrote {len(crates)} components, {len(order)} licence texts.")


if __name__ == "__main__":
    main()
