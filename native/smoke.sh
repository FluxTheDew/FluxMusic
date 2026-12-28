#!/bin/bash
# CI denemesi: uygulamayı sanal ekranda aç; ayakta kalıyor ve bir şeyler çiziyor mu bak.
# Kendi masaüstünde gerekmez. Gerekenler: xvfb, xdotool, dbus, mpv, imagemagick, mesa-vulkan-drivers.
set -e
if [ -z "$DISPLAY" ] || [ -z "$FLUX_SMOKE" ]; then
  FLUX_SMOKE=1 exec dbus-run-session -- xvfb-run -a -s "-screen 0 1360x840x24" "$0"
fi
tmp=$(mktemp -d)
shots=$(dirname "$0")/target/dist
mkdir -p "$shots"
# Sırada bir şarkı olsun ki çubuk, çalma sayfası ve sözler de çizilsin.
cat > "$tmp/library.json" <<'JSON'
{"songs": [{"id": "yt:JQhVutggvvE", "title": "Her Şeyi Yak", "artist": "Duman", "dur": 270, "thumb": "https://yt3.googleusercontent.com/iOwqcsDxgZs8G44fi4MQeEZVY4xcLH3ua7aWxXAgpZTKFGrCiWl44xUN0YsjGdpYLat3QN7Ww3VtC_Q=w120-h120-l90-rj"}]}
JSON
echo '{"ids": ["yt:JQhVutggvvE"], "index": 0, "pos": 36000, "volume": 100}' > "$tmp/queue.json"
# YouTube CI makinelerine akış vermiyor: üstünde saniye sayacı olan bir video çalınır.
mpv "av://lavfi:testsrc=size=960x720:rate=30" --no-config --audio-file="av://lavfi:sine=frequency=300" --length=90 --ovc=mpeg4 --oac=aac --msg-level=all=warn --o="$tmp/klip.mkv"
FLUX_TEST_STREAM="$tmp/klip.mkv" FLUX_GL=1 FLUX_MPV_ARGS=--ao=null "$(dirname "$0")/target/release/flux-music" --data "$tmp" 2> "$tmp/log" & app=$!
sleep 20
cat "$tmp/log"
kill -0 $app || { echo "HATA: uygulama kapandı"; exit 1; }
pgrep -P $app mpv > /dev/null || { echo "HATA: mpv çalışmıyor"; exit 1; }
# Çubuğun boş yeri çalma sayfasını, mikrofon sözleri açar (1360x840'a göre).
import -window root "$shots/ekran-1.png"
xdotool mousemove 330 800 click 1; sleep 3
import -window root "$shots/ekran-2.png"
xdotool mousemove 1108 800 click 1; sleep 8
import -window root "$shots/ekran-3.png"
# Şarkı → video, çal, ileri sar: sayaç çubuktaki süreyi izlemeli.
xdotool mousemove 603 129 click 1; sleep 12
import -window root "$shots/ekran-4.png"
xdotool mousemove 682 791 click 1; sleep 6
import -window root "$shots/ekran-5.png"
xdotool mousemove 800 820 click 1; sleep 4
import -window root "$shots/ekran-6.png"
kill -0 $app || { cat "$tmp/log"; echo "HATA: tıklayınca kapandı"; exit 1; }
colors=$(identify -format %k "$shots/ekran-3.png")
kill $app
cat "$tmp/log"
if grep -q panicked "$tmp/log"; then echo "HATA: panik"; exit 1; fi
[ "$colors" -gt 50 ] || { echo "HATA: ekran boş ($colors renk)"; exit 1; }
echo "deneme tamam ($colors renk)"
