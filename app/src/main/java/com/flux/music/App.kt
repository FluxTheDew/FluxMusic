package com.flux.music

import android.app.Application

class App : Application() {
    override fun onCreate() {
        super.onCreate()
        AndroidPlatform.init(this)
        Prefs.init()
        Library.init(filesDir)
        Stats.init(filesDir)
        YtAccount.init()
        Sc.init()
        Yt.init()
    }
}
