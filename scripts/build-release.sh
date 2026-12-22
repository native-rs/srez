#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."
project="$(pwd)"
work="$(mktemp -d)"
trap 'rm -rf -- "$work"' EXIT
version="$(cat release-version)"
[[ "$version" =~ ^[0-9]+\.[0-9]+\.[0-9]+$ ]]
[[ -z "${GITHUB_REF_NAME:-}" || "${GITHUB_REF_TYPE:-}" != tag || "$GITHUB_REF_NAME" == "v$version" ]]
for file in srez/Cargo.toml srez-setup/Cargo.toml; do
  grep -Fx "version = \"$version\"" "$file"
done
toolchain="llvm-mingw-20261202-ucrt-ubuntu-22.04-x86_64"
curl --fail --location --retry 3 "https://github.com/mstorsjo/llvm-mingw/releases/download/20261202/$toolchain.tar.xz" -o "$work/toolchain.tar.xz"
echo "a6e2251b0e80035795726afe6b8f5be7c095826ff28434188ce18c4b82f0802b  $work/toolchain.tar.xz" | sha256sum --check
tar -xJf "$work/toolchain.tar.xz" -C "$work"
source_archive="$work/ffmpeg-8.1.3.tar.xz"
curl --fail --location --retry 3 https://ffmpeg.org/releases/ffmpeg-8.1.3.tar.xz -o "$source_archive"
echo "7138d28c96d9d3e3af4ee3d8cad72741f8ffb40da90c1112235dea3ecd3178a3  $source_archive" | sha256sum --check
tar -xJf "$source_archive" -C "$work"
export PATH="$work/$toolchain/bin:$PATH"
export CARGO_TARGET_X86_64_PC_WINDOWS_GNULLVM_LINKER="$work/$toolchain/bin/x86_64-w64-mingw32-clang"
export SREZ_WINDRES="$work/$toolchain/bin/x86_64-w64-mingw32-windres"
export SREZ_X86ASM=--enable-x86asm
export SREZ_BUILD_JOBS="$(nproc)"
"$project/scripts/build-ffmpeg.sh" "$work/$toolchain" "$work/ffmpeg-8.1.3" "$work/ffmpeg"
target=x86_64-pc-windows-gnullvm
rustup target add "$target"
cargo fetch --locked --manifest-path srez-setup/Cargo.toml --target "$target"

# Build into a shared Cargo cache, but copy each executable out before the next
# feature set overwrites the conventional target/release output path.
build_app() {
  local channel="$1" destination="$2"
  shift 2
  local messages="$work/$channel.cargo.json"
  cargo build --locked --release --manifest-path srez/Cargo.toml --target "$target" \
    --target-dir "$work/app-target" --message-format=json-render-diagnostics "$@" > "$messages"
  python3 - "$messages" "$channel" "$destination" <<'PY'
import json
import shutil
import sys
from pathlib import Path

messages, channel, destination = sys.argv[1:]
with open(messages, encoding="utf-8") as output:
    binaries = [
        item for line in output if line.startswith("{")
        for item in [json.loads(line)]
        if item.get("reason") == "compiler-artifact" and item.get("executable")
        and item.get("target", {}).get("name") == "srez" and item["target"]["kind"] == ["bin"]
    ]
if len(binaries) != 1:
    raise SystemExit(f"{channel}: expected one Srez executable, found {len(binaries)}")
artifact = binaries[0]
if ("hub-preview" in artifact["features"]) != (channel == "preview"):
    raise SystemExit(f"{channel}: unexpected features {artifact['features']}")
shutil.copyfile(Path(artifact["executable"]), destination)
print(f"{channel} features verified: {artifact['features']}")
PY
}
stable="$work/SrezStable.exe"
preview="$work/SrezPreview.exe"
build_app stable "$stable"
build_app preview "$preview" --features hub-preview
if cmp -s "$stable" "$preview"; then
  echo 'Stable and Preview must not use the same executable.' >&2
  exit 1
fi

# MSI and the legacy EXE embedding it are only built from the stable executable.
python3 srez-setup/stage.py "$work/ffmpeg/ffmpeg.exe" "$source_archive" "$stable"
# This small helper is embedded in the MSI Binary table, not installed as an application.
cp "$work/app-target/$target/release/srez-unregister.exe" srez-setup/payload/srez-unregister.exe
./srez-setup/make-msi.sh
cargo build --locked --release --manifest-path srez-setup/Cargo.toml --target "$target"
mkdir -p dist preview-files
wrapper="dist/SrezSetup-$version-x64.exe"
msi="dist/Srez-$version-x64.msi"
cp "srez-setup/target/$target/release/srez-setup.exe" "$wrapper"
cp srez-setup/payload/srez.msi "$msi"

# Preview intentionally uses a separate executable. Keep common resources and
# the published filenames expected by native-setup and Hub unchanged.
cp "$preview" preview-files/Srez.exe
cp srez-setup/payload/{ffmpeg.exe,Readme.txt} preview-files/
cp srez-setup/payload/Srez-Sources.zip preview-files/FFmpeg-sources.zip

# Check the actual shipped payload, not just the intermediate Cargo outputs.
mkdir "$work/msi-verify"
msiextract -C "$work/msi-verify" "$msi" >/dev/null
python3 - "$work/msi-verify" "$stable" "$preview" "$msi" "$wrapper" <<'PY'
import hashlib
import json
import os
import pathlib
import sys

extracted, stable, preview, msi, wrapper = map(pathlib.Path, sys.argv[1:])
files = [p for p in extracted.rglob("*") if p.is_file() and p.name.lower() == "srez.exe"]
stable_bytes = stable.read_bytes()
preview_bytes = preview.read_bytes()
if len(files) != 1 or files[0].read_bytes() != stable_bytes:
    raise SystemExit("MSI does not contain the verified Stable Srez executable")
if pathlib.Path("preview-files/Srez.exe").read_bytes() != preview_bytes:
    raise SystemExit("Preview does not contain the verified Hub Preview executable")
if msi.read_bytes() not in wrapper.read_bytes():
    raise SystemExit("Standalone EXE does not embed the verified Stable MSI")
print("Stable payload sha256:", hashlib.sha256(stable_bytes).hexdigest())
print("Preview payload sha256:", hashlib.sha256(preview_bytes).hexdigest())
def spec(package, binary):
    return {"asset_name": package.name, "asset_bytes": package.stat().st_size,
            "asset_sha256": hashlib.sha256(package.read_bytes()).hexdigest(),
            "installed_exe": "Srez.exe", "installed_exe_bytes": len(binary),
            "installed_exe_sha256": hashlib.sha256(binary).hexdigest()}
directory = pathlib.Path("binding-build")
directory.mkdir(exist_ok=True)
data = {"source_commit": os.getenv("GITHUB_SHA"), "component": "native.srez",
        "bridge_rev": "9e259f8dda250699f5ff937f9549b802e9d83e2e",
        "sdk_rev": "20a032efec294e3efb025d9d46b6d5470c52b8b6",
        "tag": "v" + pathlib.Path("release-version").read_text().strip(),
        "msi_product_code": pathlib.Path("srez-setup/payload/product-code.txt").read_text().strip(),
        "packages": {"msi": spec(msi, stable_bytes), "exe": spec(wrapper, stable_bytes),
                     "native": {"installed_exe": "Srez.exe", "installed_exe_bytes": len(preview_bytes),
                                "installed_exe_sha256": hashlib.sha256(preview_bytes).hexdigest()}}}
(directory / "srez-build.json").write_text(json.dumps(data, sort_keys=True) + chr(10), encoding="utf-8")
PY
