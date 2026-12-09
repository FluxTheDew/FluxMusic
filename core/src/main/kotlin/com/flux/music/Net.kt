package com.flux.music

import okhttp3.Credentials
import okhttp3.OkHttpClient
import java.net.InetSocketAddress
import java.net.Proxy
import java.net.URI
import java.util.concurrent.TimeUnit

/** Ortak HTTP istemcisi ve "internet var mı?" soruları. */
object Net {
    const val UA = "Mozilla/5.0 (Windows NT 10.0; Win64; x64; rv:140.0) Gecko/20100101 Firefox/140.0"

    val client: OkHttpClient = OkHttpClient.Builder()
        .connectTimeout(15, TimeUnit.SECONDS)
        .readTimeout(30, TimeUnit.SECONDS)
        .retryOnConnectionFailure(true)
        .build()

    /** YouTube akış adresleri bu başlıklarla daha az 403 veriyor. */
    val streamHeaders = mapOf(
        "Origin" to "https://www.youtube.com",
        "Referer" to "https://www.youtube.com/",
    )

    /**
     * Ayarlardaki vekil sunucu (SoundCloud ülke engeli için). Biçim: host:port,
     * http://[kullanıcı:şifre@]host:port ya da socks5://host:port. Boşsa null.
     */
    data class ProxyConf(val type: Proxy.Type, val host: String, val port: Int, val user: String?, val pass: String?, val raw: String) {
        val isHttp get() = type == Proxy.Type.HTTP
    }

    fun proxyConf(): ProxyConf? {
        val raw = Prefs.get("proxy").trim().ifEmpty { return null }
        val u = runCatching { URI(if ("://" in raw) raw else "http://$raw") }.getOrNull() ?: return null
        val type = when (u.scheme?.lowercase()) {
            "socks", "socks5", "socks5h" -> Proxy.Type.SOCKS
            "http", "https" -> Proxy.Type.HTTP
            else -> return null
        }
        val host = u.host ?: return null
        val port = if (u.port > 0) u.port else if (type == Proxy.Type.SOCKS) 1080 else 8080
        val (user, pass) = u.userInfo?.split(':', limit = 2)?.let { it[0] to it.getOrNull(1) } ?: (null to null)
        return ProxyConf(type, host, port, user, pass, raw)
    }

    @Volatile private var proxied: Pair<String, OkHttpClient>? = null

    /** Vekil ayarlıysa onun üzerinden giden istemci, değilse ortak istemci. */
    fun viaProxy(): OkHttpClient {
        val c = proxyConf() ?: return client
        proxied?.let { if (it.first == c.raw) return it.second }
        val b = client.newBuilder().proxy(Proxy(c.type, InetSocketAddress.createUnresolved(c.host, c.port)))
        if (c.user != null && c.type == Proxy.Type.HTTP) {
            val cred = Credentials.basic(c.user, c.pass ?: "")
            b.proxyAuthenticator { _, resp -> resp.request.newBuilder().header("Proxy-Authorization", cred).build() }
        }
        return b.build().also { proxied = c.raw to it }
    }

    /** mpv / ffmpeg için http vekil adresi (SOCKS desteklemiyorlar). */
    fun httpProxyUrl(): String? = proxyConf()?.takeIf { it.isHttp }?.let { c ->
        "http://" + (if (c.user != null) c.user + ":" + (c.pass ?: "") + "@" else "") + c.host + ":" + c.port
    }

    // --- Tor (SoundCloud ülke engeli) -------------------------------------------------------

    private const val TOR_HOST = "127.0.0.1"
    private const val TOR_PORT = 9050

    @Volatile private var torClient: OkHttpClient? = null

    fun viaTor(): OkHttpClient = torClient ?: client.newBuilder()
        .proxy(Proxy(Proxy.Type.SOCKS, InetSocketAddress.createUnresolved(TOR_HOST, TOR_PORT)))
        .build().also { torClient = it }

    private const val TOR_SOCKS_URL = "socks5h://$TOR_HOST:$TOR_PORT"

    val torEnabled get() = Prefs.get("scNet") == "tor"

    fun viaSc(): OkHttpClient = if (torEnabled) viaTor() else viaProxy()

    fun scProxyUrl(): String? = if (torEnabled) TOR_SOCKS_URL else httpProxyUrl()

    fun online(): Boolean = Platform.online()

    /** Wi-Fi ya da kotasız ağ. */
    fun unmetered(): Boolean = Platform.unmetered()
}
