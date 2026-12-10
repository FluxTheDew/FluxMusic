package com.flux.music

import org.json.JSONObject

/** Kullanıcı ayarları. Anahtarlar arayüzdeki data-key'lerle aynı. */
object Prefs {
    private lateinit var sp: KeyValue

    private val defaults = mapOf(
        "quality" to "high",      // high | low
        "autoDl" to "off",        // off | wifi | always — sıraya/listeye eklenenleri indir
        "tap" to "now",           // now | next | end — şarkıya dokununca
        "skipOffline" to "true",  // internet yokken indirilmemişleri atla
        "dlWifiOnly" to "false",  // elle indirmeleri de sadece Wi-Fi'de yap
        "radio" to "false",       // sıra bitmeden benzer şarkılar ekle
        "dlDir" to "",            // masaüstü: indirme klasörü (boşsa uygulama verisi/music)
        "localDir" to "",         // masaüstü: yerel müzik klasörü (boşsa ~/Music)
        "volume" to "100",        // masaüstü: ses düzeyi (mpv, 0–130)
        "mode" to "yt",           // masaüstü: arayüz modu yt | sc
        "startMode" to "last",    // masaüstü: açılışta last (en son kullanılan) | yt | sc
        "autoUpdate" to "true",   // masaüstü: yeni sürümü kendiliğinden indirip kur
        // masaüstü: Discord'da "dinliyor" durumu
        "discord" to "true",
        "discordAppId" to "",     // Discord geliştirici portalındaki "Flux Music" uygulamasının kimliği
        "discordTitle" to "true", // şarkı adını göster
        "discordArtist" to "true", // sanatçıyı göster
        "discordCover" to "true", // kapağı göster
        "discordButton" to "true", // "YouTube Music'te / SoundCloud'da dinle" düğmesi
        "discordPaused" to "false", // duraklatınca da göster
        "discordStatus" to "app", // üye listesinde "… dinliyor": app | title | artist
    )

    fun init() {
        sp = Platform.store("prefs")
    }

    fun get(key: String): String = sp.get(key) ?: defaults[key] ?: ""
    fun set(key: String, value: String) {
        if (key in defaults) sp.put(key, value)
    }

    val high get() = get("quality") != "low"
    val skipOffline get() = get("skipOffline") == "true"

    // Dikkat: apply{} içinde get() JSONObject.get'e gider (boşken hata atar). Açıkça Prefs.get.
    fun json(): JSONObject {
        val o = JSONObject()
        for (k in defaults.keys) o.put(k, this.get(k))
        return o
    }
}
