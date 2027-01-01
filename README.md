# Flux Music

YouTube Music ve SoundCloud için çevrimdışı öncelikli müzik çalar. Sıra, indirmeler ve kitaplık cihazında durur.

Android, Windows ve Linux'ta çalışır. Hesap gerekmez; giriş yaparsan listelerin ve beğenilerin gelir.

## Kurulum

Dosyalar [son sürümde](../../releases/latest).

| Sistem | Dosya | Kurulum |
| --- | --- | --- |
| **Android** 8+ | `FluxTube-Music.apk` | Aç ve kur. |
| **Windows** 10/11 | `Flux-Music-windows-x86_64.zip` | Zip'i aç, `install.cmd` çalıştır. |
| **Linux** x86_64 | `Flux-Music-linux-x86_64.tar.gz` | Aç, `./install.sh` çalıştır. `mpv` gerekir. |

Bilgisayarda SoundCloud indirmeleri için ayrıca `ffmpeg` gerekir (Windows: `winget install Gyan.FFmpeg`).

Windows dosyayı tanımadığı için uyarabilir; uygulama imzalı değil.

Güncelleme uygulamanın içinden gelir: **Ayarlar → Güncelleme**.

## Bilgisayar kısayolları

| Tuş | İş |
| --- | --- |
| Boşluk | çal / duraklat |
| ← → | 5 saniye geri / ileri |
| Ctrl + ← → | önceki / sonraki şarkı |
| Ctrl + ↑ ↓, M | ses, sessiz |
| Ctrl + F | ara |
| Ctrl + J | sıra paneli |
| L | şarkı sözleri |
| Ctrl / Shift + tık | çoklu seçim |

Tek tık seçer, çift tık çalar. Şarkılar sürüklenerek sıralanır, listeye ya da sıraya bırakılır.

## İstatistikler

Ne kadar, neyi ve ne zaman dinlediğini gösterir (7 gün, 30 gün, 12 ay, tümü). Bilgisayarda sol menüde, telefonda **Kitaplık**'ın en üstünde. Sayım bu özelliğin geldiği sürümle başlar.

Cihazların aynı istatistikleri göstermesi için: hepsinde aynı YouTube hesabına gir, aynı Wi-Fi'deyken iki cihazda da uygulamayı aç, **İstatistikler → Cihazlar**'da **Eşleştir**'e bas ve iki ekrandaki kodun aynı olduğunu onayla. Sonra uygulama kapalıyken de kendiliğinden eşitlenir; farklı hesaptaki cihazla eşitlenmez. Kayıtlar yalnız eşleşen cihazlar arasında, şifreli gider; sunucu yoktur.

Eşleşme varken bilgisayarda küçük bir arka plan süreci (`flux-music --sync`) oturumla birlikte başlar, telefonda sessiz bir bildirim durur. Windows güvenlik duvarı sorarsa özel ağlarda izin ver (47830 numaralı bağlantı noktası).

## Veriler

| Sistem | Klasör |
| --- | --- |
| Windows | `%APPDATA%\flux-music` |
| Linux | `~/.local/share/flux-music` |

İlk açılışta eski masaüstü sürümünün (`fluxtube-music`) kitaplığı buraya kopyalanır; eskisi değişmez. Bilgisayarda giriş tarayıcıdan yapılır: Firefox ailesinde açık oturum okunur, Chrome ailesinde ayrı bir pencere açılır.

## Kaynak

| Klasör | İçerik |
| --- | --- |
| `app/` | Android uygulaması (Kotlin) |
| `native/` | Windows ve Linux uygulaması (Rust, [GPUI](https://gpui.rs), mpv) |

```sh
./gradlew assembleRelease                                              # Android
./native/package.sh                                                    # Linux
powershell -ExecutionPolicy Bypass -File native\windows\package.ps1    # Windows
```

`main`'e her push üç sistemde derlenip denenir. `v*` etiketi yeni sürüm yayınlar.

> YouTube ve SoundCloud'un resmî olmayan arayüzleri kullanılır; bir gün arama ya da çalma bozulursa güncelleme gerekebilir.
