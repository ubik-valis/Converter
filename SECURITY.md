# Security

## Supported versions

Only the latest release receives fixes.

## Reporting a vulnerability

Please report security problems privately, not in a public issue: open the
repository's **Security** tab on GitHub and choose **Report a vulnerability**.
You will get an answer there.

Useful to include: the version, your operating system, what happens, and a
file that shows it if you can share one.

## What to expect of Converter

- It makes no network connections and has no accounts, updates or telemetry.
- It reads the PDFs you give it and writes e-books next to them or into a
  folder you choose. It never changes or deletes a PDF.
- PDFs are untrusted input. A damaged or hostile file may be refused, but must
  never crash the app, hang it or make it write outside the output folder; the
  test suite checks this with several hundred damaged files.
- Every third-party component is listed with its licence in
  `THIRD-PARTY-NOTICES.txt`, and each release carries a machine-readable list
  (`sbom.cdx.json`).
