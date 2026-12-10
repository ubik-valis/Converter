# Compliance log

Short notes on every change that touches privacy, money, health, AI, legal
texts, licences or third-party rights. Newest first.

## 2026-12-10 · Name
- **Change:** the name is "Converter"; bundle identifier
  `io.github.ubik-valis.converter`.
- **Rule:** MarkenG (trademark conflicts), store naming rules.
- **Decision:** chosen by the publisher. "Converter" is a descriptive word, so
  it is unlikely to be protectable as a trademark and many other products use
  it. **Open:** the publisher's search in DPMAregister, EUIPO and the app
  stores, and a check of the icon, before a store release.

## 2026-12-10 · Website and release pipeline
- **Change:** static website in `site/`, GitHub Actions for tests, release
  builds and GitHub Pages.
- **Rule:** § 5 DDG (Impressum), DSGVO Art. 13 (privacy policy), TDDDG § 25.
- **Decision:** the site has no cookies, analytics, fonts or scripts from
  other servers. `site/impressum.html` and `site/privacy.html` are drafts with
  placeholders; the Pages workflow refuses to publish while placeholders
  remain. The publisher writes and approves the final legal texts.
- **Open:** GitHub Pages is hosted by GitHub (USA) and logs visitor IP
  addresses; the privacy policy has to say so.

## 2026-12-10 · Desktop app
- **Change:** Tauri 2 desktop app in `app/`.
- **Rule:** DSGVO data minimisation, TDDDG § 25, local-first.
- **Decision:** no network access, no accounts, no analytics, no crash
  reporting, no update check. The content-security policy allows only the
  app's own files. The app writes only the EPUB files the user asks for.
- **Open (legal notice):** `app/ui/publisher.js` is empty; the About window
  shows an Impressum once it is filled in.

## 2026-12-10 · Dependency licences
- **Change:** 581 third-party crates across all platforms, listed with their
  licence texts in `THIRD-PARTY-NOTICES.txt`.
- **Rule:** only permissive licences; ask before GPL/LGPL.
- **Decision:** `scripts/third_party_notices.py` fails on any licence outside
  its allow list, and CI runs it. No GPL, LGPL or AGPL code is used.
- **Needs approval:** five crates pulled in by Tauri are under **MPL-2.0**
  (`cssparser`, `cssparser-macros`, `selectors`, `dtoa-short`, `option-ext`).
  MPL-2.0 is file-level copyleft: used unmodified, the duty is to name them
  and point to their source, which the notices file does. It is not on the
  MIT/Apache/BSD list, so the publisher should confirm this is acceptable.
- **Excluded on purpose:** MuPDF (AGPL), Poppler (GPL), the `boko` AZW3 writer
  (GPL-3.0), Marker/Surya model weights (restricted). Kindle is served through
  EPUB and Send to Kindle instead.

## 2026-12-10 · Cryptography
- **Change:** the PDF engine (`pdf_oxide`) contains standard RC4, AES, MD5 and
  SHA code (RustCrypto crates) to open PDFs that are encrypted with an empty
  user password.
- **Rule:** export compliance for non-OS cryptography.
- **Decision:** no home-made cryptography; the code only decrypts documents
  the user already may open. **Open:** if the app is ever distributed through
  an app store, the export-compliance questions (e.g.
  `ITSAppUsesNonExemptEncryption`) must be answered by the publisher.

## 2026-12-09 · Protected PDFs
- **Change:** the converter refuses PDFs that need a password and PDFs whose
  permission flags forbid copying or extraction.
- **Rule:** § 95a UrhG (no circumvention of technical protection measures).
- **Decision:** no password prompt, no option to ignore permission flags, no
  DRM removal. Tests cover both refusals.

## 2026-12-09 · No AI features
- **Change:** layout analysis is rule-based.
- **Rule:** EU AI Act Art. 50.
- **Decision:** the MVP contains no machine-learning model and generates no
  content. Adding the layout or OCR models discussed in `PLAN.md` needs
  approval first.

## 2026-12-09 · Product liability
- **Rule:** ProdHaftG (software, from 09.12.2026).
- **Decision:** known limitations are documented in `README.md` and in the
  app's About window; the app reports what it could not convert instead of
  failing silently.

## 2026-12-10 · Folder conversion
- **Change:** the app and the command line can convert every PDF below a
  folder the user picks or drops.
- **Rule:** DSGVO data minimisation, local-first (CLAUDE.md §3); ProdHaftG.
- **Decision:** the folder is only read. Nothing is sent anywhere, no file
  list is stored, links out of the folder are not followed, hidden entries
  are skipped. PDFs are never modified, moved or deleted; e-books are
  written to a separate folder and never overwrite an existing file. The
  app needs no new permission (the existing file dialog now also offers
  folders).

## 2026-12-10 · Problem detection
- **Change:** every conversion ends with a verdict (good / check / poor) and
  plain-language reasons.
- **Rule:** ProdHaftG (document known limitations); EU AI Act Art. 50.
- **Decision:** the checks are fixed rules over the converted text (counts
  and thresholds); no machine-learning model, nothing leaves the device.

## 2026-12-10 · Release preparation
- **Change:** `CHANGELOG.md`, `SECURITY.md`, `RELEASE.md`; each release now
  carries a component list (`sbom.cdx.json`, CycloneDX) next to the
  third-party notices and checksums.
- **Rule:** Cyber Resilience Act (dependency list, security contact);
  ProdHaftG; § 5 DDG.
- **Decision:** security reports go through GitHub's private vulnerability
  reporting, so no personal address is published. The release workflow
  refuses to build while the publisher details (legal notice) are empty.
  Licence, publisher details, trademark check and code signing remain the
  owner's decisions and are listed in `RELEASE.md`.

## 2026-12-10 · Licence
- **Decision (owner, 2026-12-10):** the project is released under the MIT
  licence.

## 2026-12-10 · Text recognition for scanned pages (AI feature)
- **Change:** pages that are pictures of text are read by the operating
  system's text recognition (Apple Vision, macOS only) and then converted.
- **Rule:** EU AI Act Art. 50 (transparency); DSGVO, local-first; CLAUDE.md
  stop-and-ask for AI features. Approved by the owner on 2026-12-10
  ("On-device AI").
- **Decision:** recognition runs on the device through a system framework.
  No model is bundled or downloaded, no third-party SDK is added, nothing
  leaves the computer, no new permission is needed. It recognises printed
  text only; it generates no content. Every book with machine-read pages
  carries a note saying so, and the About window explains it. It can be
  switched off on the command line (`--no-text-recognition`).

## 2026-12-10 · Bundled models for text recognition and layout (AI feature)
- **Change:** scanned pages are read by models shipped inside the app:
  PP-OCRv6 (text lines and reading), PP-DocLayoutV4 (what is text, picture,
  formula, table, running head) and three PP-OCRv5 script readers. They run
  through ONNX Runtime. On macOS the system's recognition is used as well.
- **Rule:** EU AI Act Art. 50; DSGVO and TDDDG § 25 (nothing sent, no
  tracking); UrhG / licence rule (permissive only); CLAUDE.md stop-and-ask
  for AI features, third-party components and anything sent to third
  parties.
- **Decisions (owner, 2026-12-10):** "check the licenses, then implement
  them"; download of the model files approved; **option 1: a self-built
  ONNX Runtime without reporting.**
- **Licences:** all models Apache-2.0 (checked at the source, see
  `ASSETS.md`), ONNX Runtime MIT, the `ort` wrapper MIT or Apache-2.0.
  DocLayout-YOLO was rejected (AGPL-3.0).
- **Usage reporting in ONNX Runtime:** Microsoft's official builds send
  usage events to Microsoft by default. Such a build must not be shipped.
  The release workflow builds the runtime from source with `--no_telemetry`
  and refuses to continue if the library still contains the reporting code.
  In addition the converter sets `ORT_DISABLE_TELEMETRY=1` before the
  library is loaded, whatever build it is.
- **Incident, 2026-12-10:** during the first trials on the developer's Mac,
  Microsoft's official build was started seven times with reporting on,
  with dummy input and no user files. It created an identifier folder,
  which was removed. What was transmitted is not known. All later runs had
  reporting switched off (verified: nothing is created).
- **Transparency:** the models recognise printed text and page layout; they
  generate no content. Books with machine-read pages carry a note; unsure
  pages are flagged ("recognized-unsure") or left as pictures. The About
  window says that machine-learning models are used and run locally.
- **Open:** the self-built runtime has not been built yet; the workflow
  step is untested until the first release run. The privacy policy should
  mention on-device text recognition when the legal texts are written
  (owner's decision).
- **Correction, later the same day:** the first measurements of the script
  readers (15 to 30 % of letters wrong, Korean, Arabic and Hindi unusable)
  were wrong. On the Mac the runtime wrapper had silently chosen Apple's
  neural accelerator, which computes with less precision; Linux and Windows
  were never affected. The models are now pinned to the processor on every
  system, all six script readers are shipped, and the documented figures
  are the re-measured ones.
- **2026-12-10, drawing pages:** the PDF library's page-drawing feature is
  switched on (pdf_oxide `rendering`), to read pages whose text cannot be
  decoded with the same on-device text recognition. Rule: licences (only
  permissive code), AI Act transparency. Decision: 17 new components, all
  MIT, Apache-2.0, BSD or Zlib, listed in THIRD-PARTY-NOTICES.txt; nothing
  leaves the computer; the result says which pages were read this way
  (notice "redrawn").
