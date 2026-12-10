package com.flux.music

import java.io.IOException
import java.text.Normalizer
import kotlin.math.abs

/**
 * SoundCloud'da burada tam çalınamayan parçalar (ülke engeli, sadece DRM'li akış) için aynı
 * şarkıyı YouTube'da bulur. Arayüz parçayı SoundCloud parçası olarak göstermeye devam eder;
 * sadece ses YouTube'dan gelir. Bulunan eşleşme hatırlanır (bir daha aranmaz).
 */
object ScYt {
    private val sp: KeyValue by lazy { Platform.store("scyt") }

    /** SoundCloud şarkısı için YouTube videoId'si; bulunamazsa hata. */
    fun videoFor(s: Song): String {
        sp.get(s.id)?.takeIf { it.isNotEmpty() }?.let { return it }
        val vid = find(s) ?: throw IOException("SoundCloud'da burada çalınamıyor, YouTube'da da bulunamadı")
        sp.put(s.id, vid)
        Logbook.add("SYS", "${s.title}: SoundCloud'da engelli, YouTube'dan çalınıyor")
        return vid
    }

    /** Eşleşme yanlışsa unut (bir sonraki çalışta yeniden arar). */
    fun forget(id: String) = sp.put(id, null)

    private fun find(s: Song): String? {
        val title = clean(s.title)
        // SoundCloud başlıkları çoğu zaman "Sanatçı - Parça"; öyleyse sanatçıyı tekrar ekleme.
        val q = if (title.contains(" - ")) title else "${s.artist} $title"
        val res = Yt.search(q, "songs")
        var best: Pair<Double, String>? = null
        for (i in 0 until minOf(res.length(), 10)) {
            val o = res.optJSONObject(i) ?: continue
            val vid = o.optString("id").removePrefix("yt:")
            if (vid.isEmpty()) continue
            val score = score(s, title, o.optString("title"), o.optString("artist"), o.optLong("dur"))
            if (best == null || score > best.first) best = score to vid
        }
        return best?.takeIf { it.first >= 0.5 }?.second
    }

    /** 0..~2: isim benzerliği + süre yakınlığı. Süre çok farklıysa (başka sürüm) düşük. */
    private fun score(s: Song, scTitle: String, ytTitle: String, ytArtist: String, ytDur: Long): Double {
        val want = words("$scTitle ${s.artist}")
        val have = words("$ytTitle $ytArtist")
        if (want.isEmpty() || have.isEmpty()) return 0.0
        var sc = want.count { it in have }.toDouble() / want.size
        val a = s.durationSec
        if (a > 0 && ytDur > 0) {
            val d = abs(a - ytDur)
            sc += when {
                d <= 4 -> 1.0
                d <= 12 -> 0.6
                d <= 30 -> 0.1
                else -> -0.8
            }
        }
        return sc
    }

    private fun clean(t: String) = t
        .replace(Regex("(?i)[\\[(](official|audio|video|lyrics?|visuali[sz]er|hd|hq|free download|out now)[^\\])]*[\\])]"), "")
        .replace(Regex("\\s+"), " ").trim()

    private fun words(t: String): Set<String> {
        val n = Normalizer.normalize(t.lowercase(), Normalizer.Form.NFD).replace(Regex("\\p{M}"), "")
            .replace('ı', 'i')
        return n.split(Regex("[^\\p{L}\\p{N}]+")).filter { it.length > 1 && it !in STOP }.toSet()
    }

    private val STOP = setOf("feat", "ft", "the", "and", "ve", "official", "audio", "video", "remastered", "remaster")
}
