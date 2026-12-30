#!/bin/bash
# Local Apple Silicon build. All generated files stay in .local until --install.
set -euo pipefail
cd "$(dirname "$0")/.."
[[ $(uname -s) == Darwin && $(uname -m) == arm64 ]] || { echo "Нужен Mac с Apple Silicon" >&2; exit 1; }
[[ $# == 0 || ( $# == 1 && $1 == --install ) ]] || exit 2
identity_file="$HOME/Library/Application Support/Zakaz SPB Signing/identity"
local_identity=""
if [[ -n ${ZAKAZ_SIGN_IDENTITY:-} && $ZAKAZ_SIGN_IDENTITY != - ]]; then
  signing=(--sign "$ZAKAZ_SIGN_IDENTITY")
elif [[ -f "$identity_file" ]]; then
  local_identity=$(cat "$identity_file")
  [[ "$local_identity" =~ ^[A-F0-9]{40}$ ]] || { echo "Проверьте $identity_file" >&2; exit 1; }
  signing=(--keychain "$HOME/Library/Keychains/login.keychain-db" --sign "$local_identity")
elif [[ $# == 0 ]]; then
  signing=(--sign -)
else
  echo "Перед установкой выполните desktop/setup-signing.sh или укажите ZAKAZ_SIGN_IDENTITY." >&2
  exit 1
fi
if ! command -v cargo >/dev/null && [[ -x .local/cargo/bin/cargo ]]; then
  export CARGO_HOME="$PWD/.local/cargo" RUSTUP_HOME="$PWD/.local/rustup"
  export PATH="$CARGO_HOME/bin:$PATH"
fi
export CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-$PWD/.local/native-target}"
export MACOSX_DEPLOYMENT_TARGET=13.0
work="$PWD/.local/native"
mkdir -p "$work"
stage=$(mktemp -d "$work/build.XXXXXX")
trap 'rm -rf "$stage"' EXIT
archive="$work/kanzo.tar.xz"
check_archive(){
  (cd "$work" && echo "93c5503aba63cdb77cbb737b52adb7f4570a371876d4ef7924b0b43c8276dc7a  kanzo.tar.xz" | shasum -a 256 -c -)
}
if ! check_archive >/dev/null 2>&1; then
  curl -fsSL --retry 3 https://github.com/emanuele-em/kanzo/releases/download/v0.4.3/kanzo-aarch64-apple-darwin.tar.xz -o "$archive"
  check_archive
fi
mkdir "$stage/kanzo"
tar -xJf "$archive" --strip-components=1 -C "$stage/kanzo"
cargo build --workspace --release --features desktop --locked
cargo build --manifest-path desktop/Cargo.toml --release --locked
app="$stage/Zakaz SPB.app"
bin="$app/Contents/MacOS"
resources="$app/Contents/Resources"
mkdir -p "$bin" "$resources"
cp desktop/Info.plist "$app/Contents/"
plutil -lint "$app/Contents/Info.plist"
cp "$CARGO_TARGET_DIR/release/"{zakaz-spb,zakupki-mcp,zakupki-registry,zakupki-store} "$bin/"
cp "$stage/kanzo/kanzo" "$bin/"
cp "$stage/kanzo/LICENSE" "$resources/Kanzo-LICENSE.txt"
cp DESKTOP.md "$resources/"
# Ship the quantized Russian pack. Dictation never downloads models at runtime.
speech="$resources/TinyASR"
mkdir -p "$speech" .local/asr
cp desktop/licenses/{TinyASR,TinyASR-models,Silero-VAD}.txt "$speech/"
fetch_speech_model(){
  local file="$1" sha="$2" archive=".local/asr/$1.gz"
  local revision=0b8ad96c026b90e3d47e20fa2b3d7b0c87a68239
  if [[ ! -f "$archive" ]] || ! echo "$sha  $archive" | shasum -a 256 -c - >/dev/null 2>&1; then
    curl -fsSL --retry 3 "https://huggingface.co/TelegramMessenger/TinyASR/resolve/$revision/models/$file.gz" -o "$stage/$file.gz"
    echo "$sha  $stage/$file.gz" | shasum -a 256 -c -
    mv "$stage/$file.gz" "$archive"
  fi
  gzip -dc "$archive" > "$speech/$file"
}
fetch_speech_model en-ru-uk.tzf 5215d4e6c90b9c119f1267862d83833ba5b6ea9c28c5df4ebefe4265e26f2f53
fetch_speech_model silero_vad.onnx 4f4fd094f7d05a852d037c5c190c91fd2c0b87047f4f788da63ad7322e7fbc13
icons="$stage/AppIcon.iconset"
mkdir "$icons"
for n in 16 32 128 256 512; do
  for scale in 1 2; do
    suffix=""
    if [[ $scale == 2 ]]; then suffix="@2x"; fi
    sips -Z $((n*scale)) desktop/icons/icon.png --out "$icons/icon_${n}x${n}$suffix.png" >/dev/null
  done
done
iconutil -c icns "$icons" -o "$resources/AppIcon.icns"
for tool in "$bin"/*; do
  [[ "$tool" == "$bin/zakaz-spb" ]] || codesign --force "${signing[@]}" "$tool"
done
codesign --force "${signing[@]}" "$app"
codesign --verify --deep --strict --verbose=2 "$app"
if [[ -n "$local_identity" ]]; then
  codesign --verify -R="identifier \"ru.zakaz-spb.desktop\" and certificate leaf = H\"$local_identity\"" "$app"
fi
dest="$work/Zakaz SPB.app"
if [[ $# == 1 ]]; then
  mkdir -p "$HOME/Applications"
  dest="$HOME/Applications/Zakaz SPB.app"
fi
if [[ -e "$dest" ]]; then
  [[ ! -L "$dest" && $(/usr/libexec/PlistBuddy -c 'Print CFBundleIdentifier' "$dest/Contents/Info.plist") == ru.zakaz-spb.desktop ]] || { echo "Занято другим приложением: $dest" >&2; exit 1; }
  if pgrep -f "^$dest/Contents/MacOS/zakaz-spb" >/dev/null; then echo "Завершите Zakaz SPB через ⌘Q перед обновлением." >&2; exit 1; fi
  old="$work/previous-$(date +%s)-$$.app"
  mv "$dest" "$old"
  if ! mv "$app" "$dest"; then mv "$old" "$dest"; exit 1; fi
else
  mv "$app" "$dest"
fi
echo "$dest"
