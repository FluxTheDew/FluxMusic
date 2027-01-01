package com.flux.music

import org.json.JSONObject
import java.io.File

/** Basit anahtar-değer kaydı (Android'de SharedPreferences, masaüstünde JSON dosyası). */
interface KeyValue {
    fun get(key: String): String?
    fun put(key: String, value: String?)
    fun clear()
}

/**
 * Ortak çekirdeğin platformdan istedikleri. Her uygulama açılışta doldurur;
 * varsayılanlar masaüstü içindir.
 */
object Platform {
    lateinit var dataDir: File
    var log: (String) -> Unit = { println(it) }
    var online: () -> Boolean = { true }
    var unmetered: () -> Boolean = { true }
    var store: (String) -> KeyValue = { name -> FileStore(File(dataDir, "$name.json")) }
    /** Hesaptan çıkınca (Android: WebView çerezlerini sil). */
    var onLogout: () -> Unit = {}
    /** YouTube oturum çerezini tarayıcıdan sessizce tazele (yeni çerez ya da null). Masaüstü doldurur. */
    var freshYtCookie: (() -> String?)? = null
    /** Yerel ağa bağlı mı (Wi-Fi, kablo)? */
    var lan: () -> Boolean = { true }
    /** Eşleşen cihazlar değişti (Android: arka plan servisi). */
    var onPeers: () -> Unit = {}
    /** Eşitlemede öteki cihazda görünecek ad. */
    var deviceName: String = "Telefon"
    /** İndirme başladı (Android: ön plan servisi). */
    var onDownloadsActive: () -> Unit = {}
    /** HLS akışını dosyaya indir (masaüstü: ffmpeg, Android: [Hls] + MP4'e çevirme). Yoksa HLS-only parçalar indirilemez. */
    var downloadHls: ((url: String, out: java.io.File, progress: (Double) -> Unit) -> Unit)? = null
}

/** JSON dosyasında tutulan anahtar-değer kaydı. */
class FileStore(private val file: File) : KeyValue {
    private val data: JSONObject = runCatching { JSONObject(file.readText()) }.getOrElse { JSONObject() }

    @Synchronized override fun get(key: String): String? = if (data.has(key)) data.optString(key) else null

    @Synchronized override fun put(key: String, value: String?) {
        if (value == null) data.remove(key) else data.put(key, value)
        save()
    }

    @Synchronized override fun clear() {
        data.keys().asSequence().toList().forEach { data.remove(it) }
        save()
    }

    private fun save() {
        file.parentFile?.mkdirs()
        val tmp = File(file.parentFile, file.name + ".tmp")
        tmp.writeText(data.toString())
        moveOver(tmp, file)
    }
}

/**
 * Geçici dosyayı hedefin yerine koy. Windows'ta File.renameTo var olan dosyanın üstüne
 * yazamaz (sessizce false döner); kayıtlar ilk yazmadan sonra hiç güncellenmezdi.
 */
fun moveOver(tmp: File, dest: File): Boolean {
    if (tmp.renameTo(dest)) return true
    return try {
        java.nio.file.Files.move(tmp.toPath(), dest.toPath(), java.nio.file.StandardCopyOption.REPLACE_EXISTING)
        true
    } catch (e: Exception) {
        dest.delete() && tmp.renameTo(dest)
    }
}
