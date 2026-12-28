#!/bin/sh
# Dağıtım paketi: target/dist/Flux-Music-linux-x86_64.tar.gz (içinde uygulama, simgeler ve install.sh)
set -e
cd "$(dirname "$0")"
OUT=target/dist
rm -rf "$OUT"
PATH="$PATH:$HOME/.cargo/bin" # rustup PATH'e eklenmemiş olabilir
cargo build --release --locked
mkdir -p "$OUT/flux-music"
mkdir "$OUT/flux-music/icons"
cp target/release/flux-music install.sh "$OUT/flux-music/"
cp icons/*.png "$OUT/flux-music/icons/"
tar -C "$OUT" --owner=0 --group=0 -czf "$OUT/Flux-Music-linux-x86_64.tar.gz" flux-music
echo "native/$OUT/Flux-Music-linux-x86_64.tar.gz"
