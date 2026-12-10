#!/bin/sh
# FluxTube Music'i bu klasörden kullanıcıya kurar: ~/.local/share/fluxtube-music-app
# Menüye (.desktop) ve ~/.local/bin/fluxtube-music'e ekler. Kaldırmak için: ./install.sh --remove
set -e
SRC="$(cd "$(dirname "$0")" && pwd)"
DEST="${XDG_DATA_HOME:-$HOME/.local/share}/fluxtube-music-app"
APPS="${XDG_DATA_HOME:-$HOME/.local/share}/applications"
ICONS="${XDG_DATA_HOME:-$HOME/.local/share}/icons/hicolor/256x256/apps"
BIN="$HOME/.local/bin"
if [ "$1" = "--remove" ]; then
  rm -rf "$DEST" "$APPS/fluxtube-music.desktop" "$ICONS/fluxtube-music.png" "$BIN/fluxtube-music"
  echo "kaldırıldı (kitaplığın ~/.local/share/fluxtube-music içinde duruyor)"; exit 0
fi
for c in java mpv; do command -v $c >/dev/null || echo "UYARI: '$c' bulunamadı; kurman gerekiyor (java 21+, mpv; isteğe bağlı ffmpeg)"; done
if [ "$SRC" != "$DEST" ]; then rm -rf "$DEST"; mkdir -p "$DEST"; cp -a "$SRC/." "$DEST/"; fi
mkdir -p "$APPS" "$ICONS" "$BIN"
cp "$DEST/share/fluxtube-music.png" "$ICONS/fluxtube-music.png"
ln -sf "$DEST/bin/fluxtube-music" "$BIN/fluxtube-music"
sed "s|@EXEC@|$DEST/bin/fluxtube-music|" "$DEST/share/fluxtube-music.desktop" > "$APPS/fluxtube-music.desktop"
chmod +x "$APPS/fluxtube-music.desktop"
command -v update-desktop-database >/dev/null && update-desktop-database "$APPS" >/dev/null 2>&1 || true
command -v gtk-update-icon-cache >/dev/null && gtk-update-icon-cache -q "${ICONS%/256x256/apps}" >/dev/null 2>&1 || true
echo "kuruldu: menüde 'FluxTube Music' ya da terminalde: fluxtube-music"
