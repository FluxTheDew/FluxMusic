#!/bin/sh
# Flux Music'i kullanıcıya kurar (menü + ~/.local/bin/flux-music). Paketteki uygulamayı, kaynak
# klasöründe ise yeni derlediğini kurar.
# Kaldırmak için: ./install.sh --remove
set -e
cd "$(dirname "$0")"
DATA="${XDG_DATA_HOME:-$HOME/.local/share}"
APP="$DATA/applications/flux-music.desktop"
BIN="$HOME/.local/bin/flux-music"
# Eski önbellek yeni simgeyi gizler: GTK içinde yazmayan simgeyi yok sayar.
refresh_icons() {
  [ ! -f "$DATA/icons/hicolor/icon-theme.cache" ] || gtk-update-icon-cache -qtf "$DATA/icons/hicolor" 2>/dev/null || rm -f "$DATA/icons/hicolor/icon-theme.cache"
}
if [ "$1" = "--remove" ]; then
  systemctl --user disable --now flux-music-sync.service 2>/dev/null || true
  rm -f "${XDG_CONFIG_HOME:-$HOME/.config}/systemd/user/flux-music-sync.service"
  pkill -xf "$BIN --sync" 2>/dev/null || true
  rm -f "$APP" "$BIN" "$DATA"/icons/hicolor/*/apps/flux-music.png
  refresh_icons
  echo "kaldırıldı (kitaplığın $DATA/flux-music içinde duruyor)"; exit 0
fi
command -v mpv >/dev/null || echo "UYARI: 'mpv' bulunamadı; ses için gerekli"
if [ -f flux-music ]; then
  SRC=flux-music
else
  PATH="$PATH:$HOME/.cargo/bin" # rustup PATH'e eklenmemiş olabilir
  cargo build --release --locked
  SRC=target/release/flux-music
fi
install -Dm755 "$SRC" "$BIN"
for f in icons/*.png; do
  n=$(basename "$f" .png)
  install -Dm644 "$f" "$DATA/icons/hicolor/${n}x$n/apps/flux-music.png"
done
refresh_icons
mkdir -p "$(dirname "$APP")"
cat > "$APP" <<EOF
[Desktop Entry]
Type=Application
Name=Flux Music
GenericName=Müzik çalar
Comment=YouTube Music ve SoundCloud çalar, internetsiz dinleme
Exec="$BIN"
Icon=flux-music
Terminal=false
Categories=AudioVideo;Audio;Player;Music;
StartupWMClass=flux-music
EOF
echo "kuruldu: menüde 'Flux Music' ya da terminalde: $BIN"
