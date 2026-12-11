# Models for text recognition

This folder is shipped inside the app. Its contents are not kept in git.

| Folder | What it is | Source | Licence |
|---|---|---|---|
| `text-lines` | Finds the lines of text on a page | PP-OCRv6_small_det (PaddlePaddle) | Apache-2.0 |
| `text` | Reads a line: Latin-script languages, Chinese, Japanese | PP-OCRv6_small_rec (PaddlePaddle) | Apache-2.0 |
| `layout` | Tells text from pictures, formulas, tables, running heads | PP-DocLayoutV4 (PaddlePaddle) | Apache-2.0 |
| `cyrillic_…`, `el_…`, `arabic_…`, `korean_…`, `devanagari_…`, `th_…` | Readers for Cyrillic, Greek, Arabic, Korean, Devanagari and Thai | PP-OCRv5 mobile (PaddlePaddle) | Apache-2.0 |
| `libonnxruntime.*` / `onnxruntime.dll` | Runs the models | ONNX Runtime (Microsoft), built without usage reporting | MIT |

Fill it with:

```bash
python3 scripts/fetch_models.py --dev-runtime
```

Every file is pinned to one revision and checked against its SHA-256; see
`scripts/fetch_models.py` and `ASSETS.md`.

`--dev-runtime` fetches Microsoft's official ONNX Runtime, which contains
Microsoft's usage reporting. The converter switches that off before the
library is loaded, but this build is for development and tests only. The
runtime shipped to users is built by the release workflow with
`--no_telemetry`, which leaves the reporting code out altogether.

Without this folder the converter still works: on macOS it uses the
system's text recognition, elsewhere scanned pages are kept as pictures.
