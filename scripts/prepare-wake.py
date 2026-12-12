"""Install only the pinned CPU wake-word assets next to a local desktop build."""
import argparse
import hashlib
from pathlib import Path
import subprocess
import tarfile

ROOT = Path(__file__).resolve().parents[1]
CACHE = ROOT / ".local"
BASE = "https://github.com/k2-fsa/sherpa-onnx/releases/download/"
MODEL = "sherpa-onnx-kws-zipformer-zh-en-3M-2025-12-20"
ARCHIVES = {
    "models": ("kws-models", MODEL, "68447f4fbc67e70eee3a93961f36e81e98f47aef73ce7e7ca00885c6cd3616a6"),
    "mac": ("v1.12.23", "sherpa-onnx-v1.12.23-osx-universal2-shared-no-tts",
            "a304cce7db9ac20a3b28f9d9205f5ad4e48e372ab91018373a3a1432aaf1fcde"),
    "win": ("v1.12.23", "sherpa-onnx-v1.12.23-win-x64-shared-MD-MinSizeRel-no-tts",
            "c31d1981b39115f3b3a726a9c2d959afc34205f0c6829dac2f55aefb1b2692ee"),
}

def install(target, directory, files):
    tag, folder, expected = ARCHIVES[target]
    filename = folder + ".tar.bz2"
    archive = CACHE / filename
    if not archive.exists():
        subprocess.run(["curl", "-fsSL", "--retry", "2", BASE + tag + "/" + filename,
                        "-o", str(archive)], check=True)
    if hashlib.sha256(archive.read_bytes()).hexdigest() != expected:
        raise SystemExit(f"Unexpected SHA-256 for {filename}")
    directory.mkdir(parents=True, exist_ok=True)
    with tarfile.open(archive) as package:
        for src, dest in files.items():
            resource = package.extractfile(folder + "/" + src)
            path = directory / dest
            path.write_bytes(resource.read())
            if dest.endswith(".dylib"):
                subprocess.run(["codesign", "--force", "--sign", "-", path], check=True)

def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("target", choices=["mac", "win"])
    parser.add_argument("directory", type=Path, help="Windows exe directory, macOS .app/Contents or dev target directory")
    args = parser.parse_args()
    CACHE.mkdir(exist_ok=True)
    mac = args.target == "mac"
    bundle = mac and args.directory.name == "Contents"
    resources = args.directory / "Resources" if bundle else args.directory
    libraries = args.directory / "Frameworks" if bundle else args.directory / "wake"
    names = (["libsherpa-onnx-c-api.dylib", "libonnxruntime.1.23.2.dylib"] if mac else
             ["sherpa-onnx-c-api.dll", "onnxruntime.dll", "onnxruntime_providers_shared.dll"])
    install(args.target, libraries, {"lib/" + name: name for name in names})
    install("models", resources / "wake", {
        "encoder-epoch-13-avg-2-chunk-8-left-64.int8.onnx": "encoder.onnx",
        "decoder-epoch-13-avg-2-chunk-8-left-64.onnx": "decoder.onnx",
        "joiner-epoch-13-avg-2-chunk-8-left-64.onnx": "joiner.onnx",
        "tokens.txt": "tokens.txt",
    })

if __name__ == "__main__":
    main()
