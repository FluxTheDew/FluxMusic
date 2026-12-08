plugins {
    kotlin("jvm") version "2.0.21"
    application
}

kotlin {
    jvmToolchain(21)
    sourceSets["main"].kotlin.srcDir("../core/src/main/kotlin")
}

dependencies {
    implementation("com.github.teamnewpipe:NewPipeExtractor:v0.27.1")
    implementation("com.squareup.okhttp3:okhttp:4.12.0")
    implementation("org.json:json:20240303") // Android'de yerleşik, masaüstünde değil
    implementation("org.xerial:sqlite-jdbc:3.46.1.3") // varsayılan tarayıcının (Firefox/Zen) çerez dosyası
    testImplementation(kotlin("test"))
}

application {
    mainClass.set("com.flux.music.desktop.MainKt")
    // Günlük her zaman UTF-8 (Türkçe harfler bozulmasın).
    applicationDefaultJvmArgs = listOf("-Dstdout.encoding=UTF-8", "-Dstderr.encoding=UTF-8", "-Xmx256m")
}
