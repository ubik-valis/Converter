#!/usr/bin/env python3
"""Writes a CycloneDX 1.5 list of every crate in the released programs.

    python3 scripts/sbom.py > sbom.cdx.json

Deterministic: no timestamps or random identifiers, so the same sources give
the same file.
"""
import json, subprocess, sys

OURS = {"converter", "converter-app"}


def main():
    meta = json.loads(
        subprocess.check_output(
            ["cargo", "metadata", "--format-version", "1", "--locked"], text=True
        )
    )
    by_id = {p["id"]: p for p in meta["packages"]}
    # Only what is linked into the programs: normal dependencies, followed
    # from our own crates. Build and test tools are left out.
    nodes = {n["id"]: n for n in meta["resolve"]["nodes"]}
    todo = [p["id"] for p in meta["packages"] if p["name"] in OURS]
    seen = set()
    while todo:
        pid = todo.pop()
        if pid in seen:
            continue
        seen.add(pid)
        for dep in nodes[pid]["deps"]:
            if any(k["kind"] is None for k in dep["dep_kinds"]):
                todo.append(dep["pkg"])
    version = next(p["version"] for p in meta["packages"] if p["name"] == "converter")
    components = []
    for pid in sorted(seen, key=lambda i: (by_id[i]["name"], by_id[i]["version"])):
        p = by_id[pid]
        if p["name"] in OURS:
            continue
        c = {
            "type": "library",
            "name": p["name"],
            "version": p["version"],
            "purl": f"pkg:cargo/{p['name']}@{p['version']}",
        }
        if p.get("license"):
            c["licenses"] = [{"expression": p["license"]}]
        components.append(c)
    json.dump(
        {
            "bomFormat": "CycloneDX",
            "specVersion": "1.5",
            "version": 1,
            "metadata": {
                "component": {"type": "application", "name": "Converter", "version": version}
            },
            "components": components,
        },
        sys.stdout,
        indent=1,
    )
    sys.stdout.write("\n")


if __name__ == "__main__":
    main()
