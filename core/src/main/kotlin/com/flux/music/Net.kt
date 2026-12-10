package com.flux.music

import okhttp3.OkHttpClient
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

    fun online(): Boolean = Platform.online()

    /** Wi-Fi ya da kotasız ağ. */
    fun unmetered(): Boolean = Platform.unmetered()
}
