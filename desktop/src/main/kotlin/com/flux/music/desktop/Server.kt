package com.flux.music.desktop

import com.flux.music.Downloads
import com.flux.music.Library
import com.flux.music.Logbook
import com.flux.music.Net
import com.sun.net.httpserver.HttpExchange
import com.sun.net.httpserver.HttpServer
import org.json.JSONArray
import java.io.File
import java.net.InetSocketAddress
import java.net.URLDecoder
import java.security.SecureRandom
import java.util.Collections
import java.util.concurrent.Executors

/**
 * Arayüzü (ortak web klasörü) ve köprüyü sunan yerel sunucu. Sadece 127.0.0.1;
 * köprü çağrıları her açılışta değişen anahtar ister, Host başlığı da denetlenir
 * (tarayıcıda açık başka bir site bu sunucuyu kullanamasın).
 */
class Server(private val webDir: File, private val bridge: Bridge, port: Int) {
    val token: String = ByteArray(24).also { SecureRandom().nextBytes(it) }.joinToString("") { "%02x".format(it) }
    private val http = HttpServer.create(InetSocketAddress("127.0.0.1", port), 0)
    val port: Int get() = http.address.port
    private val noArt = Collections.synchronizedSet(HashSet<String>())

    init {
        http.executor = Executors.newCachedThreadPool { r -> Thread(r, "http").apply { isDaemon = true } }
        http.createContext("/") { ex -> handle(ex) }
    }

    fun start() = http.start()
    fun stop() = http.stop(0)

    private fun hostOk(ex: HttpExchange): Boolean {
        val h = ex.requestHeaders.getFirst("Host") ?: return false
        return h == "127.0.0.1:$port" || h == "localhost:$port"
    }

    private fun handle(ex: HttpExchange) {
        try {
            if (!hostOk(ex)) return reply(ex, 403, "text/plain", "host".toByteArray())
            val path = ex.requestURI.rawPath
            when {
                path.startsWith("/fm/") -> fm(ex, path.removePrefix("/fm/"))
                path.startsWith("/art/") -> art(ex, URLDecoder.decode(path.removePrefix("/art/"), "UTF-8"))
                path == "/fm-shim.js" -> reply(ex, 200, "text/javascript", shim())
                else -> static(ex, path)
            }
        } catch (e: Throwable) {
            Logbook.add("ERR", "sunucu: ${e.message}")
            runCatching { reply(ex, 500, "text/plain", (e.message ?: "hata").toByteArray()) }
        }
    }

    private fun fm(ex: HttpExchange, name: String) {
        if (ex.requestMethod != "POST" || ex.requestHeaders.getFirst("X-FM-Token") != token) {
            return reply(ex, 403, "text/plain", "token".toByteArray())
        }
        val args = JSONArray(ex.requestBody.readBytes().toString(Charsets.UTF_8).ifBlank { "[]" })
        val (type, text) = try {
            bridge.call(name, args)
        } catch (e: NoSuchMethodException) {
            return reply(ex, 404, "text/plain", "yok: $name".toByteArray())
        }
        ex.responseHeaders.add("X-FM-Type", type)
        reply(ex, 200, "text/plain; charset=utf-8", text.toByteArray())
    }

    private fun static(ex: HttpExchange, path: String) {
        val rel = path.trimStart('/').ifEmpty { "index.html" }
        val f = File(webDir, URLDecoder.decode(rel, "UTF-8")).canonicalFile
        if (!f.path.startsWith(webDir.canonicalPath + File.separator) || !f.isFile) {
            return reply(ex, 404, "text/plain", "yok".toByteArray())
        }
        var bytes = f.readBytes()
        if (f.name == "index.html") {
            // Köprü (window.FM) app.js'ten önce yüklensin; anahtar sayfaya gömülü.
            val html = bytes.toString(Charsets.UTF_8).replace(
                "<script src=\"app.js\"></script>",
                "<script>window.FM_TOKEN=\"$token\";window.FM_ART=\"/art/\";" +
                    // Geliştirme: ?mobile=1 ile arayüz telefondaki gibi açılır (Android arayüzünü denemek için).
                    (if (ex.requestURI.rawQuery.orEmpty().contains("mobile=1")) "" else "window.FM_DESKTOP=true;") + "</script>" +
                    "<script src=\"fm-shim.js\"></script>\n  <script src=\"app.js\"></script>",
            )
            check(html.contains("fm-shim.js")) { "index.html'de app.js betiği bulunamadı" }
            bytes = html.toByteArray()
        }
        reply(ex, 200, mime(f.name), bytes)
    }

    private fun shim(): ByteArray =
        javaClass.getResourceAsStream("/fm-shim.js")?.readBytes() ?: error("fm-shim.js paketlenmemiş")

    /** Kapaklar: Android'deki https://fm.art/<id> yakalamasının karşılığı. */
    private fun art(ex: HttpExchange, id: String) {
        val f = artFile(id)
        if (f == null || !f.isFile || f.length() == 0L) return reply(ex, 404, "text/plain", ByteArray(0))
        ex.responseHeaders.add("Cache-Control", "max-age=86400")
        reply(ex, 200, "image/jpeg", f.readBytes())
    }

    private fun artFile(id: String): File? {
        if (id.startsWith("pl:")) {
            val pid = id.removePrefix("pl:")
            Library.coverFile(pid).takeIf { it.isFile }?.let { return it }
            val p = Library.playlist(pid) ?: return null
            val cached = Library.artFile("pl:$pid-${p.thumb?.hashCode() ?: 0}")
            if (!cached.isFile && !p.thumb.isNullOrEmpty() && Net.online()) runCatching {
                Net.client.newCall(okhttp3.Request.Builder().url(p.thumb!!).header("User-Agent", Net.UA).build()).execute().use { r ->
                    if (r.isSuccessful) r.body?.bytes()?.takeIf { it.isNotEmpty() }?.let { cached.writeBytes(it) }
                }
            }
            return if (cached.isFile) cached else p.songs.firstOrNull()?.let { artFile(it) }
        }
        val f = Library.artFile(id)
        if (!f.isFile && id !in noArt) {
            Library.get(id)?.takeIf { it.isRemote && Net.online() }?.let { Downloads.saveArt(it) }
            if (!f.isFile) noArt.add(id)
        }
        return f
    }

    private fun reply(ex: HttpExchange, code: Int, type: String, body: ByteArray) {
        ex.responseHeaders.add("Content-Type", type)
        ex.sendResponseHeaders(code, if (body.isEmpty()) -1 else body.size.toLong())
        if (body.isNotEmpty()) ex.responseBody.use { it.write(body) } else ex.close()
    }

    private fun mime(name: String) = when (name.substringAfterLast('.').lowercase()) {
        "html" -> "text/html; charset=utf-8"
        "js" -> "text/javascript; charset=utf-8"
        "css" -> "text/css; charset=utf-8"
        "woff2" -> "font/woff2"
        "gif" -> "image/gif"
        "png" -> "image/png"
        "webp" -> "image/webp"
        "svg" -> "image/svg+xml"
        else -> "application/octet-stream"
    }
}
