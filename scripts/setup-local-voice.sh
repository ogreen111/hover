#!/bin/bash
set -euo pipefail
umask 077

profile=${HOVER_DATA_DIR:-"$HOME/Library/Application Support/ReflexDesk"}
[[ "$profile" = /* ]] || { echo "Use an absolute HOVER_DATA_DIR" >&2; exit 1; }
dest="$profile/local-voice"
[[ ! -L "$dest" ]] || { echo "Refusing symlinked local-voice directory" >&2; exit 1; }
mkdir -p "$dest"
cd "$dest"
work=$(mktemp -d .build.XXXXXXXX)
trap 'rm -rf "$work"' EXIT

curl -fLsS https://codeload.github.com/ggml-org/whisper.cpp/tar.gz/refs/tags/v1.8.2 -o "$work/source.tar.gz"
curl -fLsS https://huggingface.co/ggerganov/whisper.cpp/resolve/5359861c739e955e79d9a303bcbc70fb988958b1/ggml-base.en.bin -o "$work/model.bin"
shasum -a 256 -c - <<SUMS
bcee25589bb8052d9e155369f6759a05729a2022d2a8085c1aa4345108523077  $work/source.tar.gz
a03779c86df3323075f5e796cb2ce5029f00ec8869eee3fdfb897afe36c6d002  $work/model.bin
SUMS

tar -xzf "$work/source.tar.gz" -C "$work"
cmake -S "$work/whisper.cpp-1.8.2" -B "$work/build" -DCMAKE_BUILD_TYPE=Release \
    -DBUILD_SHARED_LIBS=OFF -DGGML_METAL=OFF -DGGML_OPENMP=OFF -DWHISPER_BUILD_TESTS=OFF
cmake --build "$work/build" --target whisper-cli --parallel 4
install -m 600 "$work/model.bin" ggml-base.en.bin
install -m 700 "$work/build/bin/whisper-cli" whisper-cli
echo "Installed in $dest"
