package com.flux.music

import org.json.JSONArray
import org.json.JSONObject
import java.io.DataInputStream
import java.io.File
import java.io.IOException
import java.math.BigInteger
import java.net.DatagramPacket
import java.net.DatagramSocket
import java.net.InetAddress
import java.net.InetSocketAddress
import java.net.ServerSocket
import java.net.Socket
import java.nio.ByteBuffer
import java.security.KeyFactory
import java.security.KeyPair
import java.security.KeyPairGenerator
import java.security.MessageDigest
import java.security.SecureRandom
import java.security.interfaces.ECPublicKey
import java.security.spec.ECGenParameterSpec
import java.security.spec.ECPoint
import java.security.spec.ECPublicKeySpec
import java.util.concurrent.ConcurrentHashMap
import java.util.concurrent.CopyOnWriteArrayList
import java.util.concurrent.LinkedBlockingQueue
import java.util.concurrent.TimeUnit
import javax.crypto.Cipher
import javax.crypto.KeyAgreement
import javax.crypto.Mac
import javax.crypto.spec.GCMParameterSpec
import javax.crypto.spec.SecretKeySpec

/**
 * İstatistikleri aynı ağdaki, aynı YouTube hesabına girişli cihazlarla eşitler. Bilgisayardaki karşılığı
 * native/src/sync.rs (iletişimin anlatımı orada); biçim değişirse ikisi birlikte değişmeli.
 *
 * Telefon kendiliğinden yoklamaz (pil): yeni dinlemede, ağ değişince ve ekran açıkken bağlanır,
 * bağlantı açık kalır; bilgisayar da onu arar.
 */
object Sync {
    private const val PROTO = "flux-sync-1"
    private const val PORT = 47830
    private const val REPLY = 20_000L
    /** Bilgisayar 4 dakikada bir yokluyor; bundan uzun sessizlik kopmuş bağlantıdır. */
    private const val SILENCE = 10 * 60_000
    private const val CONFIRM = 120_000L
    private val SHOWN = setOf("farklı YouTube hesabı", "eşleşme kaldırılmış", "anahtar uymuyor")

    private class Peer(val id: String, @Volatile var name: String, val key: String, @Volatile var addr: String, @Volatile var at: Long) {
        @Volatile var status = ""
        @Volatile var dialed = 0L
    }

    private class Near(val id: String, val name: String, val addr: InetSocketAddress, val at: Long)

    /** state: wait | code | yes | no | done | hata yazısı */
    private class Pair(val id: String, val name: String, @Volatile var state: String, @Volatile var code: String = "")

    private val peers = ConcurrentHashMap<String, Peer>()
    private val near = ConcurrentHashMap<String, Near>()
    @Volatile private var pair: Pair? = null
    private val pairing = java.util.concurrent.atomic.AtomicBoolean()
    private val store by lazy { Platform.store("sync") }
    /** Denemede iki kopya aynı makinede çalışabilsin. */
    internal var port = PORT
    /** Uygulama ekranda: yakındaki cihazları ara, eşleştirmeye açık ol. */
    @Volatile var open = false
    @Volatile private var node: Node? = null

    fun init(dir: File) {
        val id = store.get("device") ?: random(8).also { store.put("device", it) }
        peers.clear()
        runCatching {
            val a = JSONArray(store.get("peers") ?: "[]")
            for (i in 0 until a.length()) a.getJSONObject(i).let { o ->
                peers[o.getString("id")] = Peer(o.getString("id"), o.getString("name"), o.getString("key"), o.getString("addr"), o.optLong("at"))
            }
        }
        Stats.init(dir, id)
        Stats.onChange = { node?.poke() }
    }

    private fun savePeers() {
        val a = JSONArray()
        peers.values.forEach { a.put(JSONObject().put("id", it.id).put("name", it.name).put("key", it.key).put("addr", it.addr).put("at", it.at)) }
        store.put("peers", a.toString())
    }

    fun paired() = peers.isNotEmpty()

    @Synchronized
    fun start() {
        node?.let { it.poke(); return }
        runCatching { node = Node().also { it.start() } }.onFailure { Logbook.add("ERR", "eşitleme başlatılamadı: ${it.message}") }
    }

    @Synchronized
    fun stop() {
        node?.close()
        node = null
        near.clear()
    }

    /** Deneme: bu adresteki cihaza kendini tanıt. */
    internal fun greet(to: InetSocketAddress) { node?.say(to) }

    fun networkChanged() { node?.run { fresh = true; poke() } }

    // --- arayüz ---

    fun json(): JSONObject {
        val list = JSONArray()
        peers.values.sortedBy { it.name }.forEach { p ->
            list.put(JSONObject().put("id", p.id).put("name", p.name).put("live", node?.live(p.id) == true).put("at", p.at).put("status", p.status))
        }
        val around = JSONArray()
        val since = System.currentTimeMillis() - 30_000
        near.values.filter { it.at > since && !peers.containsKey(it.id) }.sortedBy { it.name }.forEach { around.put(JSONObject().put("id", it.id).put("name", it.name)) }
        return JSONObject().put("signed", YtAccount.accountId != null).put("peers", list).put("near", around)
            .put("pair", pair?.let { JSONObject().put("name", it.name).put("code", it.code).put("state", it.state) } ?: JSONObject.NULL)
    }

    /** Yakındaki cihazla eşleştirmeyi başlat. */
    fun ask(id: String) {
        val to = near[id] ?: return
        node?.run { bg("eşleştirme") { askPair(to) } }
    }

    /** "Kodlar aynı mı?" yanıtı; bitmiş eşleştirmede yazıyı kaldırır. */
    fun answer(yes: Boolean) {
        val p = pair ?: return
        when (p.state) {
            "code" -> p.state = if (yes) "yes" else "no"
            "wait", "yes", "no" -> {}
            else -> pair = null
        }
    }

    fun forget(id: String) {
        peers.remove(id)
        savePeers()
        node?.hangUp { it.peer.id == id }
        Platform.onPeers()
    }

    // --- şifreleme ---

    private fun hex(b: ByteArray) = b.joinToString("") { "%02x".format(it) }

    private fun unhex(s: String): ByteArray {
        if (s.length % 2 != 0) throw IOException("bozuk anahtar")
        return ByteArray(s.length / 2) { (s.substring(it * 2, it * 2 + 2).toIntOrNull(16) ?: throw IOException("bozuk anahtar")).toByte() }
    }

    private fun random(n: Int) = hex(ByteArray(n).also { SecureRandom().nextBytes(it) })

    private fun sha(vararg parts: String): ByteArray = MessageDigest.getInstance("SHA-256").digest(parts.joinToString("|").toByteArray())

    private fun mac(key: ByteArray, vararg parts: String): ByteArray =
        Mac.getInstance("HmacSHA256").run { init(SecretKeySpec(key, "HmacSHA256")); doFinal(parts.joinToString("|").toByteArray()) }

    /** Ağda hesabın adı yerine dolaşan özet; cihaza göre değişir. */
    private fun tag(id: String, account: String) = hex(sha(PROTO, id, account)).take(16)

    private fun keypair(): KeyPair = KeyPairGenerator.getInstance("EC").run { initialize(ECGenParameterSpec("secp256r1")); generateKeyPair() }

    private fun publicHex(k: KeyPair): String {
        val w = (k.public as ECPublicKey).w
        fun part(n: BigInteger) = n.toString(16).padStart(64, '0')
        return "04" + part(w.affineX) + part(w.affineY)
    }

    private fun shared(mine: KeyPair, theirs: String): ByteArray {
        val b = unhex(theirs)
        if (b.size != 65 || b[0].toInt() != 4) throw IOException("bozuk anahtar")
        val point = ECPoint(BigInteger(1, b.copyOfRange(1, 33)), BigInteger(1, b.copyOfRange(33, 65)))
        val key = KeyFactory.getInstance("EC").generatePublic(ECPublicKeySpec(point, (mine.public as ECPublicKey).params))
        return KeyAgreement.getInstance("ECDH").run { init(mine.private); doPhase(key, true); generateSecret() }
    }

    /** (kalıcı anahtar, ekranda karşılaştırılacak kod) */
    private fun agreed(secret: ByteArray, idD: String, idL: String, pubD: String, pubL: String, nonce: String): kotlin.Pair<ByteArray, String> {
        val c = sha(PROTO, "code", idD, idL, pubD, pubL, nonce)
        val n = (ByteBuffer.wrap(c).int.toLong() and 0xffffffffL) % 1_000_000
        return mac(secret, PROTO, "pair", idD, idL, pubD, pubL) to n.toString().padStart(6, '0')
    }

    /** Tek yönün şifresi: her ileti sıradaki sayıyla, tekrar ya da eksik ileti açılmaz. */
    private class Seal(key: ByteArray, side: String, nd: String, nl: String) {
        private val k = SecretKeySpec(mac(key, PROTO, side, nd, nl), "AES")
        private var n = 0L

        private fun crypt(mode: Int, b: ByteArray): ByteArray = Cipher.getInstance("AES/GCM/NoPadding").run {
            init(mode, k, GCMParameterSpec(128, ByteBuffer.allocate(12).putInt(0).putLong(n++).array()))
            doFinal(b)
        }

        fun seal(o: JSONObject) = crypt(Cipher.ENCRYPT_MODE, o.toString().toByteArray())
        fun open(b: ByteArray) = JSONObject(String(try { crypt(Cipher.DECRYPT_MODE, b) } catch (e: java.security.GeneralSecurityException) { throw IOException("anahtar uymuyor") }))
    }

    // --- ileti ---

    private fun Socket.put(b: ByteArray) {
        getOutputStream().write(ByteBuffer.allocate(4 + b.size).putInt(b.size).put(b).array())
    }

    private fun Socket.put(o: JSONObject) = put(o.toString().toByteArray())

    private fun Socket.take(max: Int): ByteArray {
        val d = DataInputStream(getInputStream())
        val n = d.readInt()
        if (n !in 0..max) throw IOException("ileti çok büyük")
        return ByteArray(n).also { d.readFully(it) }
    }

    /** El sıkışma iletisi (şifresiz). */
    private fun Socket.takeOpen(): JSONObject {
        val o = JSONObject(String(take(4096)))
        if (o.has("err")) throw IOException(short(o.getString("err")))
        return o
    }

    private fun short(s: String) = s.filter { !it.isISOControl() }.take(200)

    private fun JSONObject.text(k: String) = short(getString(k)).ifEmpty { throw IOException("bozuk ileti") }

    private fun isLocal(a: InetAddress) = a is java.net.Inet4Address && (a.isSiteLocalAddress || a.isLinkLocalAddress || a.isLoopbackAddress)

    private fun parse(addr: String) = InetSocketAddress(addr.substringBeforeLast(':'), addr.substringAfterLast(':').toInt())

    private fun show(a: InetSocketAddress) = a.address.hostAddress + ":" + a.port

    private fun haveOf(o: JSONObject?): Map<String, Long> = o?.keys()?.asSequence()?.associateWith { o.getLong(it) } ?: emptyMap()

    private fun newest(rows: List<Stats.Row>): Map<String, Long> = rows.groupBy { it.dev }.mapValues { e -> e.value.maxOf { it.rev } }

    private sealed class Msg {
        class Hi(val have: Map<String, Long>, val cleared: Long) : Msg()
        class Has(val have: Map<String, Long>) : Msg()
        class Cleared(val at: Long) : Msg()
        /** Karşı taraf bizden yanıt bekliyor. */
        object Reply : Msg()
        object Ack : Msg()
        object Push : Msg()
        object End : Msg()
    }

    private class Conn(val peer: Peer, val dialer: Boolean, val sock: Socket) {
        val out = LinkedBlockingQueue<Msg>()
    }

    /** Açık yuvalar ve iş parçacıkları; [start] ile kurulur, [stop] ile kapanır. */
    private class Node {
        private val me = Stats.device
        private val udp = DatagramSocket(null).apply { reuseAddress = true; broadcast = true; bind(InetSocketAddress(Sync.port)) } // yalın "port" burada yuvanınki
        private val tcp = try { ServerSocket().apply { reuseAddress = true; bind(InetSocketAddress(Sync.port)) } } catch (e: IOException) { udp.close(); throw e }
        private val conns = CopyOnWriteArrayList<Conn>()
        private val wake = java.lang.Object()
        private var poked = true
        @Volatile var fresh = true
        @Volatile private var closed = false
        @Volatile private var account = YtAccount.accountId

        fun start() {
            bg("eşitleme") { loop() }
            bg("duyuru") { hear() }
            bg("kapı") {
                while (!closed) {
                    val s = tcp.accept()
                    if (isLocal(s.inetAddress) && conns.size < 16) bg("gelen") { s.use(::welcome) } else s.close()
                }
            }
        }

        fun close() {
            closed = true
            udp.close()
            tcp.close()
            hangUp { true }
            poke()
        }

        fun bg(name: String, work: () -> Unit) {
            Thread({
                try { work() } catch (e: Exception) {
                    // Kopan bağlantı olağan; kalıcı nedenler note() ile gösteriliyor.
                    if (!closed && e !is IOException) Logbook.add("ERR", "eşitleme ($name): ${e.message ?: e.javaClass.simpleName}")
                }
            }, "sync-$name").apply { isDaemon = true }.start()
        }

        fun poke() = synchronized(wake) { poked = true; wake.notifyAll() }

        fun live(id: String) = conns.any { it.peer.id == id }

        fun hangUp(which: (Conn) -> Boolean) = conns.filter(which).forEach { runCatching { it.sock.close() } }

        private fun loop() {
            while (!closed) {
                synchronized(wake) {
                    if (!poked) wake.wait(if (open) 5000L else 0L)
                    poked = false
                }
                if (closed) return
                val now = YtAccount.accountId
                if (now != account) {
                    account = now
                    hangUp { true }
                    near.clear()
                }
                conns.forEach { it.out.add(Msg.Push) }
                if (now == null || !Platform.lan()) continue
                val again = fresh
                fresh = false
                peers.values.forEach { dial(it, if (open) 15_000 else 3_000) }
                if (open || again) say(InetSocketAddress("255.255.255.255", port))
            }
        }

        // --- bulma ---

        /** [call]: sana ulaşamadım, eşleştirme için sen bağlan. */
        fun say(to: InetSocketAddress, call: Boolean = false, reply: Boolean = false) {
            val a = account ?: return
            val b = JSONObject().put("p", PROTO).put("id", me).put("name", Platform.deviceName).put("tag", tag(me, a))
                .put("port", port).put("call", call).put("re", reply).toString().toByteArray()
            runCatching { udp.send(DatagramPacket(b, b.size, to)) }
        }

        private fun hear() {
            val b = ByteArray(1500)
            while (!closed) {
                val p = DatagramPacket(b, b.size)
                try { udp.receive(p) } catch (e: IOException) { if (closed) return; Thread.sleep(200); continue }
                runCatching { heard(JSONObject(String(b, 0, p.length)), p) }
            }
        }

        private fun heard(o: JSONObject, p: DatagramPacket) {
            val a = account ?: return
            if (!isLocal(p.address) || o.optString("p") != PROTO) return
            val id = o.text("id")
            if (id == me || o.optString("tag") != tag(id, a)) return
            val at = InetSocketAddress(p.address, o.optInt("port", PORT))
            if (!o.optBoolean("re")) say(InetSocketAddress(p.address, p.port), reply = true)
            val n = Near(id, o.text("name"), at, System.currentTimeMillis())
            near[id] = n
            val peer = peers[id]
            if (peer != null) {
                if (peer.addr != show(at)) { peer.addr = show(at); savePeers() }
                dial(peer, 3_000)
            } else if (o.optBoolean("call") && open && !pairing.get()) bg("eşleştirme") { askPair(n) }
        }

        // --- bağlantılar ---

        private fun reach(a: InetSocketAddress) = Socket().apply {
            try { connect(a, 3000); ready(this) } catch (e: Exception) { close(); throw e }
        }

        private fun ready(s: Socket) { s.tcpNoDelay = true; s.soTimeout = 10_000 }

        private fun dial(p: Peer, every: Long) {
            val now = System.nanoTime() / 1_000_000
            synchronized(p) {
                if (live(p.id) || p.dialed != 0L && now - p.dialed < every) return
                p.dialed = now
            }
            bg("giden") {
                reach(parse(p.addr)).use { s ->
                    note(p) {
                        val nd = random(16)
                        s.put(JSONObject().put("t", "sync").put("id", me).put("n", nd))
                        talk(s, p, true, nd, s.takeOpen().text("n"))
                    }
                }
            }
        }

        private fun welcome(s: Socket) {
            ready(s)
            val o = s.takeOpen()
            when (o.optString("t")) {
                "sync" -> {
                    val p = peers[o.text("id")].takeIf { account != null }
                    if (p == null) { s.put(JSONObject().put("err", "eşleşme kaldırılmış")); return }
                    val nl = random(16)
                    note(p) {
                        val nd = o.text("n")
                        s.put(JSONObject().put("n", nl))
                        talk(s, p, false, nd, nl)
                    }
                }
                "pair" -> try { answerPair(s, o) } catch (e: IOException) { runCatching { s.put(JSONObject().put("err", e.message ?: "bağlantı koptu")) } }
            }
        }

        private fun note(p: Peer, work: () -> Unit) {
            try { work() } catch (e: IOException) { if (e.message in SHOWN) p.status = e.message!!; throw e }
        }

        /** Bağlantı kopana kadar döner. */
        private fun talk(s: Socket, p: Peer, dialer: Boolean, nd: String, nl: String) {
            val key = unhex(p.key)
            val hash = hex(sha(PROTO, "account", account ?: return))
            val mine = Seal(key, if (dialer) "d" else "l", nd, nl)
            val theirs = Seal(key, if (dialer) "l" else "d", nd, nl)
            val c = Conn(p, dialer, s)
            val hi = JSONObject().put("t", "hi").put("account", hash).put("name", Platform.deviceName)
                .put("have", JSONObject(Stats.have())).put("cleared", Stats.cleared)
            bg("yazan") { s.use { sendLoop(c, mine, hi) } }
            try { readLoop(c, theirs, hash) } finally { conns.remove(c); c.out.add(Msg.End) }
        }

        private fun readLoop(c: Conn, seal: Seal, hash: String) {
            val p = c.peer
            while (true) {
                val o = seal.open(c.sock.take(1 shl 20))
                val kind = o.optString("t")
                if (kind != "hi" && c !in conns) throw IOException("bozuk ileti")
                when (kind) {
                    "hi" -> {
                        if (o.optString("account") != hash) throw IOException("farklı YouTube hesabı")
                        c.sock.soTimeout = SILENCE
                        // Aynı yönden ikinci bağlantı: eskisi kopmuş da haberimiz olmamıştır.
                        hangUp { it.peer.id == p.id && it.dialer == c.dialer }
                        conns.add(c)
                        // Listeye girdikten sonra: arada yazılan dinleme atlanmasın.
                        c.out.add(Msg.Hi(haveOf(o.optJSONObject("have")), o.optLong("cleared")))
                        Stats.clearUntil(o.optLong("cleared"))
                        p.name = o.text("name")
                        p.status = ""
                        met(p)
                    }
                    "rows" -> {
                        val a = o.getJSONArray("rows")
                        val rows = List(a.length()) { Stats.Row.of(a.getJSONObject(it)) }
                        // Önce "bunlar onda var" ki kendi kaydını geri göndermeyelim.
                        c.out.add(Msg.Has(newest(rows)))
                        Stats.merge(rows)
                        c.out.add(Msg.Reply)
                        met(p)
                    }
                    "clear" -> {
                        c.out.add(Msg.Cleared(o.optLong("at")))
                        Stats.clearUntil(o.optLong("at"))
                        c.out.add(Msg.Reply)
                    }
                    "ping" -> c.out.add(Msg.Reply)
                    "ok" -> { c.out.add(Msg.Ack); met(p) }
                }
            }
        }

        private fun met(p: Peer) {
            p.at = System.currentTimeMillis()
            savePeers()
        }

        /** Yazan iş parçacığı; okuyan hiç yazmaz ki iki taraf birbirini beklerken kilitlenmesin. */
        private fun sendLoop(c: Conn, seal: Seal, hi: JSONObject) {
            fun send(o: JSONObject) = c.sock.put(seal.seal(o))
            send(hi)
            var have: HashMap<String, Long>? = null
            var cleared = 0L
            var due = 0L
            val clock = { System.nanoTime() / 1_000_000 }
            while (true) {
                val m = if (due == 0L) c.out.take() else c.out.poll(maxOf(1, due - clock()), TimeUnit.MILLISECONDS) ?: throw IOException("yanıt gelmedi")
                when (m) {
                    is Msg.Hi -> { have = HashMap(m.have); cleared = m.cleared }
                    is Msg.Has -> have?.let { h -> m.have.forEach { (d, r) -> h[d] = maxOf(r, h[d] ?: 0) } }
                    is Msg.Cleared -> cleared = maxOf(cleared, m.at)
                    Msg.Ack -> { due = 0; continue }
                    Msg.Reply -> send(JSONObject().put("t", "ok"))
                    Msg.Push -> {}
                    Msg.End -> return
                }
                val h = have ?: continue
                if (Stats.cleared > cleared) {
                    cleared = Stats.cleared
                    send(JSONObject().put("t", "clear").put("at", cleared))
                    due = clock() + REPLY
                }
                for (rows in Stats.rowsAfter(h).chunked(300)) {
                    send(JSONObject().put("t", "rows").put("rows", JSONArray().apply { rows.forEach { put(it.json()) } }))
                    h.putAll(newest(rows))
                    due = clock() + REPLY
                }
            }
        }

        // --- eşleştirme ---

        fun askPair(to: Near) {
            if (!pairing.compareAndSet(false, true)) return
            val p = Pair(to.id, to.name, "wait").also { pair = it }
            val s = try { reach(to.addr) } catch (e: IOException) {
                pairing.set(false)
                // Onun güvenlik duvarı kesiyor olabilir: o bağlansın.
                say(to.addr, call = true)
                Thread.sleep(10_000)
                if (pair === p) p.state = "cihaza ulaşılamadı; öteki cihazdan başlatmayı dene"
                return
            }
            try {
                s.use {
                    val k = keypair()
                    val pub = publicHex(k)
                    val n = random(16)
                    val a = account ?: throw IOException("önce giriş yap")
                    s.put(JSONObject().put("t", "pair").put("id", me).put("name", Platform.deviceName).put("tag", tag(me, a)).put("port", port).put("commit", hex(sha(pub, n))))
                    val o = s.takeOpen()
                    val theirs = o.text("pub")
                    if (o.text("id") != to.id || o.optString("tag") != tag(to.id, a)) throw IOException("farklı YouTube hesabı")
                    s.put(JSONObject().put("pub", pub).put("n", n))
                    val (key, code) = agreed(shared(k, theirs), me, to.id, pub, theirs, n)
                    confirm(s, p, to.addr, key, code, "yes d", "yes l")
                }
            } catch (e: Exception) { p.state = e.message ?: "bağlantı koptu" } finally { pairing.set(false) }
        }

        private fun answerPair(s: Socket, o: JSONObject) {
            val a = account ?: throw IOException("öteki cihazda YouTube girişi yok")
            val id = o.text("id")
            val commit = o.text("commit")
            if (o.optString("tag") != tag(id, a)) throw IOException("farklı YouTube hesabı")
            if (!open) throw IOException("öteki cihazda da Flux Music'i aç")
            if (!pairing.compareAndSet(false, true)) throw IOException("öteki cihaz başka bir eşleştirmeyle meşgul")
            val p = Pair(id, o.text("name"), "wait")
            try {
                val k = keypair()
                val pub = publicHex(k)
                s.put(JSONObject().put("id", me).put("name", Platform.deviceName).put("tag", tag(me, a)).put("pub", pub))
                val r = s.takeOpen()
                val theirs = r.text("pub")
                val n = r.text("n")
                // Anahtarını bizimkini görmeden seçmişti; sonradan değiştiremez.
                if (hex(sha(theirs, n)) != commit) throw IOException("güvenlik denetimi geçmedi")
                pair = p
                val (key, code) = agreed(shared(k, theirs), id, me, theirs, pub, n)
                confirm(s, p, InetSocketAddress(s.inetAddress, o.optInt("port", PORT)), key, code, "yes l", "yes d")
            } catch (e: Exception) { p.state = e.message ?: "bağlantı koptu"; throw e } finally { pairing.set(false) }
        }

        /** Kodu göster; iki taraf da onaylarsa anahtarı sakla. */
        private fun confirm(s: Socket, p: Pair, addr: InetSocketAddress, key: ByteArray, code: String, mine: String, theirs: String) {
            p.code = code
            p.state = "code"
            s.soTimeout = CONFIRM.toInt()
            val got = LinkedBlockingQueue<Result<JSONObject>>()
            bg("onay") { got.add(runCatching { s.takeOpen() }) }
            val expect = hex(mac(key, PROTO, theirs))
            val end = System.nanoTime() + CONFIRM * 1_000_000
            var me = false
            var them = false
            while (!(me && them)) {
                if (System.nanoTime() > end) throw IOException("süre doldu")
                got.poll(200, TimeUnit.MILLISECONDS)?.let {
                    if (it.getOrNull()?.optString("yes") == expect) them = true else throw IOException("öteki cihaz onaylamadı")
                }
                when (p.state) {
                    "yes" -> if (!me) { me = true; s.put(JSONObject().put("yes", hex(mac(key, PROTO, mine)))) }
                    "code" -> {}
                    else -> throw IOException("vazgeçildi")
                }
            }
            peers[p.id] = Peer(p.id, p.name, hex(key), show(addr), 0)
            savePeers()
            p.state = "done"
            Platform.onPeers()
            poke()
        }
    }
}
