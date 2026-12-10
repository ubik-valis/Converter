#!/usr/bin/env python3
"""Fetch the models for text recognition into app/models.

The models are not kept in git (about 190 MB). Each file is pinned to one
revision and checked against its SHA-256, so a build always ships exactly
the files that were reviewed (see ASSETS.md).

    python3 scripts/fetch_models.py                 # models only
    python3 scripts/fetch_models.py --dev-runtime   # plus a runtime for development

The runtime (ONNX Runtime) that is shipped to users is built by the release
workflow without usage reporting. `--dev-runtime` fetches Microsoft's
official build instead, for development and tests only: it contains
Microsoft's usage reporting, which this project switches off before the
library is loaded (ORT_DISABLE_TELEMETRY=1). Never ship it.
"""

import hashlib
import io
import os
import platform
import shutil
import sys
import tarfile
import urllib.request
import zipfile

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
DEST = os.path.join(ROOT, "app", "models")
HUB = "https://huggingface.co/PaddlePaddle/{repo}/resolve/{rev}/{file}"

# folder in app/models, repository, revision, {file: sha256}
MODELS = [
    ("text-lines", "PP-OCRv6_small_det_onnx", "28fe5895c24fd108c19eb3e8479f4ab385fbfc62", {
        "inference.onnx": "d73e0058b7a8086bbd57f3d10b8bcd4ff95363f67e06e2762b5e814fe9c9410e",
        "inference.yml": "193f435274bf9f0b5f71a929bbfbcf148282df7e633b34e7c373e8f44741b516",
    }),
    ("text", "PP-OCRv6_small_rec_onnx", "b8f84f0b80c529de40b4fbb3544b84fa7233a513", {
        "inference.onnx": "5435fd747c9e0efe15a96d0b378d5bd157e9492ed8fd80edf08f30d02fa24634",
        "inference.yml": "ab078671bb49f06228eadccd34f1bb501e157f7a047095ffb943ba81512c77d1",
    }),
    ("layout", "PP-DocLayoutV4_onnx", "70eac53301e3c064b848e7c9ec89b30a6f8d65ff", {
        "inference.onnx": "88729081d05408c7435a0c8766dc62f03d655767cca220bae00742e7a0cdf49a",
        "inference.yml": "12073ce49d0f7c96fc5ad5ebda2098267913b6b4a21fe453a9085765034ee408",
    }),
    ("cyrillic_PP-OCRv5_mobile_rec", "cyrillic_PP-OCRv5_mobile_rec_onnx", "2cef88145434beb8afa9dd82d77d799eb1ad7b29", {
        "inference.onnx": "5371ee1ddaa7983cc62d0818d99e982b6804638c85e4f960d59a574094e172e5",
        "inference.yml": "5c76cc91fa98410178a09f498db10050d0ec1634a660053d3005ab7be581f501",
    }),
    ("th_PP-OCRv5_mobile_rec", "th_PP-OCRv5_mobile_rec_onnx", "1d4adbbafb1034a2fd6618498575b81ea7b69f69", {
        "inference.onnx": "27618be66018f8598ac0a526a593f9f1cebf794e7eded93428e8fb016e537f5f",
        "inference.yml": "f6ba7fefc38ca1ff398ddafa75d67d16e0b3757c4e6c833adffee98a981766c9",
    }),
    ("el_PP-OCRv5_mobile_rec", "el_PP-OCRv5_mobile_rec_onnx", "8152b89d2ee0e1d4c92decab75fe75e5e3d836b6", {
        "inference.onnx": "2acf17fcaea2bc81b878e311e6263b8885f48bb03796f75f9f30ed3242bbaa6d",
        "inference.yml": "17d85b2fe2d2f24cd4ab07bcbc33e0c126859b956ced36e281dc65e2d0c1f0bf",
    }),
]

RUNTIME_VERSION = "1.32.0"
RUNTIME = "https://github.com/microsoft/onnxruntime/releases/download/v{v}/{name}"
# (system, machine) -> archive, sha256, library inside it, name it gets
DEV_RUNTIMES = {
    ("Darwin", "arm64"): (
        "onnxruntime-osx-arm64-{v}.tgz",
        "8ddca23f532b9d4fbb279ba9b08dab6c0ac94fdc9aec2eb44a1db7049216c043",
        "lib/libonnxruntime.{v}.dylib", "libonnxruntime.dylib"),
    ("Linux", "x86_64"): (
        "onnxruntime-linux-x64-{v}.tgz",
        "bb169b7e374731730d2ae406fb39de7be4b315f413a9132efe896261c31bb503",
        "lib/libonnxruntime.so.{v}", "libonnxruntime.so"),
    ("Windows", "AMD64"): (
        "onnxruntime-win-x64-{v}.zip",
        "aaa1d04fcf86bd31e84b90bc0cbde80e632bd0720dcc5d8ba05c4fe45c09d127",
        "lib/onnxruntime.dll", "onnxruntime.dll"),
}


def sha256(path):
    h = hashlib.sha256()
    with open(path, "rb") as f:
        for block in iter(lambda: f.read(1 << 20), b""):
            h.update(block)
    return h.hexdigest()


def download(url, path, want):
    if os.path.isfile(path) and sha256(path) == want:
        return False
    os.makedirs(os.path.dirname(path), exist_ok=True)
    part = path + ".part"
    request = urllib.request.Request(url, headers={"User-Agent": "converter-build"})
    with urllib.request.urlopen(request, timeout=120) as response, open(part, "wb") as out:
        shutil.copyfileobj(response, out)
    got = sha256(part)
    if got != want:
        os.remove(part)
        sys.exit("checksum mismatch for %s\n  expected %s\n  got      %s" % (url, want, got))
    os.replace(part, path)
    return True


def models():
    for folder, repo, rev, files in MODELS:
        for name, digest in files.items():
            url = HUB.format(repo=repo, rev=rev, file=name)
            path = os.path.join(DEST, folder, name)
            print(("fetched  " if download(url, path, digest) else "present  ") + os.path.relpath(path, ROOT))


def dev_runtime():
    key = (platform.system(), platform.machine())
    if key not in DEV_RUNTIMES:
        sys.exit("no development runtime pinned for %s %s" % key)
    archive, digest, inside, name = [s.format(v=RUNTIME_VERSION) for s in DEV_RUNTIMES[key]]
    target = os.path.join(DEST, name)
    if os.path.isfile(target):
        print("present  " + os.path.relpath(target, ROOT))
        return
    cache = os.path.join(ROOT, "target", "onnxruntime-dev", archive)
    download(RUNTIME.format(v=RUNTIME_VERSION, name=archive), cache, digest)
    if archive.endswith(".zip"):
        with zipfile.ZipFile(cache) as z:
            member = next(n for n in z.namelist() if n.endswith(inside))
            data = z.read(member)
    else:
        with tarfile.open(cache) as t:
            member = next(m for m in t.getmembers() if m.name.endswith(inside) and m.isfile())
            data = t.extractfile(member).read()
    with open(target, "wb") as out:
        out.write(data)
    print("fetched  %s (Microsoft's build: development and tests only)" % os.path.relpath(target, ROOT))


if __name__ == "__main__":
    models()
    if "--dev-runtime" in sys.argv[1:]:
        dev_runtime()
