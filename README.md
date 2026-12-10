# Flux Music

YouTube Music ve SoundCloud için çevrimdışı öncelikli çalar: sıra, indirme ve kitaplık cihazında durur.

## Kurulum

Dosyalar [son sürümde](../../releases/latest).

| Sistem | Adımlar |
| --- | --- |
| **Android** | `FluxTube-Music.apk` dosyasını indir ve aç. |
| **Windows 10/11** | `FluxTube-Music-windows.zip` dosyasını aç, `install.cmd` çalıştır. Java ve mpv paketin içinde. |
| **Linux** | `FluxTube-Music-linux.tar.gz` dosyasını aç, `./install.sh` çalıştır. Gerekenler: `java` 21+, `mpv`, `python-gobject` + `webkit2gtk-4.1`. |

macOS paketi yok. Güncellemeler uygulamanın içinden: **AYAR → GÜNCELLEME**.

## Derleme

```sh
./gradlew assembleRelease                      # Android
./gradlew -p desktop distTar                   # Linux
powershell -File desktop\windows\package.ps1   # Windows (JDK 21 gerekir)
```

> YouTube'un resmi olmayan arayüzünü kullanır; arama ya da akış bozulursa NewPipeExtractor sürümünü yükseltmek genelde yeter.
