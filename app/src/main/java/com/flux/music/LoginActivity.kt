package com.flux.music

import android.annotation.SuppressLint
import android.app.Activity
import android.graphics.Color
import android.os.Bundle
import android.view.ViewGroup
import android.webkit.CookieManager
import android.webkit.WebView
import android.webkit.WebViewClient
import android.widget.FrameLayout
import kotlin.concurrent.thread

/**
 * Google'ın (ya da SoundCloud'un) kendi giriş sayfası. Şifreyi onlar alır; biz sadece
 * giriş bittikten sonra çerezleri okuyup saklıyoruz: YouTube'da music.youtube.com
 * çerezleri, SoundCloud'da oauth_token.
 */
class LoginActivity : Activity() {
    companion object { const val SERVICE = "service" }

    private lateinit var web: WebView
    private var done = false

    @SuppressLint("SetJavaScriptEnabled")
    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        window.statusBarColor = Color.BLACK
        window.navigationBarColor = Color.BLACK
        val cm = CookieManager.getInstance()
        cm.setAcceptCookie(true)

        val root = FrameLayout(this).apply { setBackgroundColor(Color.BLACK) }
        web = WebView(this).apply {
            settings.javaScriptEnabled = true
            settings.domStorageEnabled = true
            // Google, gömülü tarayıcı işaretini ("; wv") görünce girişi reddedebiliyor.
            settings.userAgentString = settings.userAgentString.replace("; wv", "")
            cm.setAcceptThirdPartyCookies(this, true)
            webViewClient = object : WebViewClient() {
                override fun onPageFinished(view: WebView, url: String) {
                    if (sc) { checkSc(cm); return }
                    if (done || !url.startsWith("https://music.youtube.com")) return
                    val c = cm.getCookie("https://music.youtube.com") ?: return
                    if (!c.contains("SAPISID=")) return
                    done = true
                    cm.flush()
                    YtAccount.save(c)
                    thread(isDaemon = true) { runCatching { YtAccount.fetchInfo() } }
                    setResult(RESULT_OK)
                    finish()
                }
            }
        }
        root.addView(web, ViewGroup.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.MATCH_PARENT))
        root.setOnApplyWindowInsetsListener { v, insets ->
            @Suppress("DEPRECATION")
            v.setPadding(insets.systemWindowInsetLeft, insets.systemWindowInsetTop, insets.systemWindowInsetRight, insets.systemWindowInsetBottom)
            insets
        }
        setContentView(root)
        if (sc) {
            web.loadUrl("https://soundcloud.com/signin")
            poll(cm)
            return
        }
        web.loadUrl(
            "https://accounts.google.com/ServiceLogin?ltmpl=music&service=youtube&passive=true" +
                "&continue=https%3A%2F%2Fwww.youtube.com%2Fsignin%3Faction_handle_signin%3Dtrue%26next%3Dhttps%253A%252F%252Fmusic.youtube.com%252F"
        )
    }

    private val sc get() = intent.getStringExtra(SERVICE) == "soundcloud"

    /** SoundCloud girişi sayfa yüklenmeden de bitebiliyor (açılır pencere / JS): çerezi düzenli yokla. */
    private fun poll(cm: CookieManager) {
        if (done || isFinishing) return
        checkSc(cm)
        web.postDelayed({ poll(cm) }, 1500)
    }

    private fun checkSc(cm: CookieManager) {
        if (done) return
        val token = cm.getCookie("https://soundcloud.com")?.split(";")?.map { it.trim() }
            ?.firstOrNull { it.startsWith("oauth_token=") }?.substringAfter("=")?.takeIf { it.isNotEmpty() } ?: return
        done = true
        cm.flush()
        // Doğrulama ağ isteği: ana iş parçacığında olmaz.
        thread(isDaemon = true) {
            val ok = runCatching { Sc.save(token) }.onFailure { Logbook.add("ERR", it.message ?: "SoundCloud girişi") }.isSuccess
            runOnUiThread { setResult(if (ok) RESULT_OK else RESULT_CANCELED); finish() }
        }
    }

    @Deprecated("Activity API")
    override fun onBackPressed() {
        if (web.canGoBack()) web.goBack() else {
            @Suppress("DEPRECATION")
            super.onBackPressed()
        }
    }

    override fun onDestroy() {
        web.destroy()
        super.onDestroy()
    }
}
