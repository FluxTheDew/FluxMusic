#!/bin/sh
# Günlükteki hataları çalışmanın özet sayfasına yaz: annotate.sh <günlük> <kalıp>
text=$(grep -E -A7 "$2" "$1" | head -c 3500 | sed 's/%/%25/g' | awk '{printf "%s%%0A", $0}')
echo "::error::${text:-günlükte hata satırı bulunamadı}"
