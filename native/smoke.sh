#!/bin/bash
# CI denemesi: uygulamayı sanal ekranda aç; ayakta kalıyor ve bir şeyler çiziyor mu bak.
# Kendi masaüstünde gerekmez. Gerekenler: xvfb, dbus, mpv, imagemagick, mesa-vulkan-drivers.
set -e
if [ -z "$DISPLAY" ] || [ -z "$FLUX_SMOKE" ]; then
  FLUX_SMOKE=1 exec dbus-run-session -- xvfb-run -a -s "-screen 0 1360x840x24" "$0"
fi
tmp=$(mktemp -d)
FLUX_GL=1 FLUX_MPV_ARGS=--ao=null "$(dirname "$0")/target/release/flux-music" --data "$tmp" 2> "$tmp/log" & app=$!
sleep 20
cat "$tmp/log"
kill -0 $app || { echo "HATA: uygulama kapandı"; exit 1; }
pgrep -P $app mpv > /dev/null || { echo "HATA: mpv çalışmıyor"; exit 1; }
colors=$(import -window root png:- | identify -format %k -)
kill $app
if grep -q panicked "$tmp/log"; then echo "HATA: panik"; exit 1; fi
[ "$colors" -gt 50 ] || { echo "HATA: ekran boş ($colors renk)"; exit 1; }
echo "deneme tamam ($colors renk)"
