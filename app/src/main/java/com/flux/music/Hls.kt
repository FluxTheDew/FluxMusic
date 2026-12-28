package com.flux.music

import java.io.File
import java.io.IOException
import java.net.URI

/**
 * HLS akış listesindeki parçaları sırayla indirip tek dosyada birleştirir (ffmpeg olmadan).
 * SoundCloud'un HLS akışları şifresiz: AAC için fMP4 (başta EXT-X-MAP ile init parçası),
 * MP3 / Opus için düz parçalar. fMP4 birleşimi ileri sarılamaz; Android onu ayrıca normal
 * MP4'e çevirir.
 */
object Hls {
    /** Birleşik dosyayı [out]'a yazar. fMP4 ise true (init + moof parçaları). */
    fun concat(url: String, out: File, progress: (Double) -> Unit = {}): Boolean {
        val list = text(url)
        if (!list.trimStart().startsWith("#EXTM3U")) throw IOException("HLS: akış listesi değil")
        val lines = list.lines().map { it.trim() }.filter { it.isNotEmpty() }
        if (lines.any { it.startsWith("#EXT-X-KEY") && !it.contains("METHOD=NONE") }) throw IOException("HLS: şifreli akış")
        if (lines.any { it.startsWith("#EXT-X-STREAM-INF") }) {
            // Ana liste: ilk alt listeye geç.
            val sub = lines.firstOrNull { !it.startsWith("#") } ?: throw IOException("HLS: alt liste yok")
            return concat(resolve(url, sub), out, progress)
        }
        val init = lines.firstOrNull { it.startsWith("#EXT-X-MAP") }
            ?.let { Regex("URI=\"([^\"]+)\"").find(it)?.groupValues?.get(1) }
            ?.let { resolve(url, it) }
        val segs = lines.filter { !it.startsWith("#") }.map { resolve(url, it) }
        if (segs.isEmpty()) throw IOException("HLS: parça yok")
        out.outputStream().buffered(256 * 1024).use { o ->
            init?.let { o.write(bytes(it)) }
            segs.forEachIndexed { i, s ->
                if (Thread.currentThread().isInterrupted) throw InterruptedException()
                o.write(bytes(s))
                progress((i + 1).toDouble() / segs.size)
            }
        }
        return init != null
    }

    private fun resolve(base: String, ref: String): String = URI(base).resolve(ref).toString()

    private fun text(url: String) = String(bytes(url), Charsets.UTF_8)

    /** Parçayı indir; kısa ağ hatalarında iki kez daha dener. */
    private fun bytes(url: String): ByteArray {
        var last: IOException? = null
        repeat(3) { attempt ->
            try {
                val req = okhttp3.Request.Builder().url(url).header("User-Agent", Net.UA)
                    .apply { Net.streamHeaders.forEach { (k, v) -> header(k, v) } }.build()
                Net.client.newCall(req).execute().use { r ->
                    if (!r.isSuccessful) throw IOException("HLS: HTTP ${r.code}")
                    return r.body?.bytes() ?: throw IOException("HLS: boş yanıt")
                }
            } catch (e: IOException) {
                last = e
                if (attempt < 2) Thread.sleep(700L * (attempt + 1))
            }
        }
        throw last ?: IOException("HLS: indirilemedi")
    }
}
