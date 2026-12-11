# Releasing Converter

## Before the first public release

These are the owner's decisions; nothing here can be settled by a script.

- [x] **Licence.** MIT (`LICENSE`). The copyright line names the GitHub
      account; change it to a legal name if you prefer.
- [ ] **Publisher details** in `app/ui/publisher.js`, `site/impressum.html`
      and `site/privacy.html` (legal notice under § 5 DDG, privacy policy).
      The release workflow refuses to build while they are empty.
- [ ] **Name and icon** checked for trademark conflicts (DPMAregister, EUIPO,
      app stores).
- [ ] **MPL-2.0 components.** Five crates that come with the app framework
      use MPL-2.0. They are used unmodified and listed in
      `THIRD-PARTY-NOTICES.txt`; confirm that this is acceptable.
- [ ] **Code signing.** Without the Apple and Windows signing secrets the
      installers are unsigned and both systems warn on first start.
- [ ] **Private vulnerability reporting** switched on in the repository's
      settings (Security → Private vulnerability reporting); `SECURITY.md`
      points reporters there.

## Every release

- [ ] `cargo test --workspace --no-fail-fast` passes locally and on the build
      server for macOS, Windows and Linux.
- [ ] Version is the same in `Cargo.toml`, `app/Cargo.toml` and
      `app/tauri.conf.json`; `Cargo.lock` is up to date.
- [ ] `CHANGELOG.md` has a section for the version, with its date.
- [ ] `python3 scripts/third_party_notices.py --check` passes.
- [ ] README: features, limitations and screenshots describe this version.
- [ ] The About window and the website still say what the app really does
      (no network access, nothing collected). `COMPLIANCE.md` is up to date.
- [ ] No secrets, keys or personal files in the repository.
- [ ] The packaged app was started once on a real machine: drop a PDF, drop a
      folder, review and save a book.
- [ ] The owner has looked at the draft release and approves it.

## How

```bash
git tag v0.1.0
```

```bash
git push origin v0.1.0
```

The Release workflow tests, builds installers for macOS (Apple silicon and
Intel), Windows and Linux plus the command-line tool, and attaches
checksums, the third-party notices and a component list (`sbom.cdx.json`).
The release is created as a **draft**: look it over on GitHub, then publish
it by hand.

## Text-recognition models and their runtime

The installers carry `app/models` (about 220 MB of models plus the runtime
library). The release workflow

1. fetches the models with `scripts/fetch_models.py` (pinned revisions,
   SHA-256 checked),
2. builds ONNX Runtime 1.32.0 from source with `--no_telemetry` for each
   target (cached afterwards; the first build takes about an hour per
   system),
3. refuses to go on if the built library still contains Microsoft's
   reporting code,
4. puts the library next to the models, where the app and the command-line
   tool look for it.

- [ ] First run of the runtime build watched and fixed where needed (it has
      never run).
- [ ] On macOS, check that the signed and notarised app still loads
      `libonnxruntime.dylib` from its resources.
- [ ] Never copy the runtime from `scripts/fetch_models.py --dev-runtime`
      into a release: that is Microsoft's build with usage reporting.
