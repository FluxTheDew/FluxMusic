/* FLUX::MUSIC arayüzü.
 *
 * `window.FM` Kotlin tarafındaki köprü (MainActivity.Bridge). Tarayıcıda
 * açılırsa (geliştirme) sahte bir köprü devreye giriyor.
 *
 * Kural: hiçbir dokunuş mevcut sırayı sessizce silmez. Sırayı değiştiren tek
 * şeyler açıkça "ÇAL / KARIŞIK / TEMİZLE" diyen düğmeler.
 */
(function () {
  "use strict";

  const $ = (s, r) => (r || document).querySelector(s);
  const $$ = (s, r) => Array.from((r || document).querySelectorAll(s));
  /**
   * innerHTML yerine: aynı kalan üst düzey öğeler (satırlar, raflar) yerinde kalır, sadece değişenler
   * yenilenir. Kapaklar baştan yüklenmez, kaydırma konumu kaymaz, sayfa "yenilenmiş" gibi titremez.
   */
  function setHtml(el, h) {
    if (el._src === h && el._n === el.childNodes.length) return;
    const t = document.createElement("template");
    t.innerHTML = h;
    const next = Array.from(t.content.childNodes);
    if (next.some((n) => n.nodeType !== 1) || Array.from(el.childNodes).some((n) => n.nodeType !== 1)) {
      el.innerHTML = h;
      for (const c of el.children) c._h = c.outerHTML;
    } else {
      const pool = new Map();
      for (const c of el.children) if (c._h) { const a = pool.get(c._h); if (a) a.push(c); else pool.set(c._h, [c]); }
      const nodes = next.map((n) => {
        const k = n.outerHTML;
        const a = pool.get(k);
        if (a && a.length) return a.shift();
        n._h = k;
        return n;
      });
      nodes.forEach((n, i) => { if (el.children[i] !== n) el.insertBefore(n, el.children[i] || null); });
      while (el.children.length > nodes.length) el.lastElementChild.remove();
    }
    el._src = h;
    el._n = el.childNodes.length;
  }
  const FM = window.FM || mockBridge();
  // Masaüstü (yerel sunucu + mpv): telefona özgü yazılar/ayarlar gizlenir, geniş ekran düzeni.
  const DESKTOP = !!window.FM_DESKTOP;
  // SoundCloud: masaüstünde ve onu destekleyen Android sürümünde (köprüde scAccount var).
  const HAS_SC = DESKTOP || !!(window.FM && window.FM.scAccount);
  if (DESKTOP) {
    document.documentElement.classList.add("desktop");
  }
  const DEV = DESKTOP ? "bilgisayar" : "telefon";
  const DEV_UP = DESKTOP ? "BİLGİSAYAR" : "TELEFON";
  // Teşhis: Kotlin "başladı / hazır" ve dokunuş sayısını görsün (arayüz açılmazsa teşhis penceresi).
  try { if (FM.boot) FM.boot("start"); } catch (e) { /* yok */ }
  document.addEventListener("pointerdown", () => { try { if (FM.touch) FM.touch(); } catch (e) { /* yok */ } }, true);

  // --- JS hatası: ekranda kırmızı şerit + OLAYLAR'a kayıt (telefonda hata ayıklamak için) ---------
  function showErr(msg) {
    try { if (FM.jsError) FM.jsError(String(msg)); } catch (e) { /* yok */ }
    const el = document.getElementById("jserr");
    if (!el) return;
    el.hidden = false;
    el.textContent = "HATA: " + msg + "\n(kapatmak için dokun · AYAR → OLAYLAR'da da var)";
  }
  window.addEventListener("error", (e) => showErr((e.message || "hata") + " @" + (e.lineno || "?") + ":" + (e.colno || "?")));
  window.addEventListener("unhandledrejection", (e) => showErr("promise: " + ((e.reason && e.reason.message) || e.reason)));
  document.getElementById("jserr").addEventListener("click", (e) => { e.currentTarget.hidden = true; });

  // --- Kotlin'e uzun işler: FM.x(req, …) → FMcb(req, sonuç) -------------------------

  let reqN = 0;
  const waiting = new Map();
  window.FMcb = (id, json) => {
    const cb = waiting.get(id);
    waiting.delete(id);
    if (!cb) return;
    let r;
    try { r = JSON.parse(json); } catch (e) { cb.rej(e); return; }
    if (r.ok) cb.res(r.data); else cb.rej(new Error(r.error || "hata"));
  };
  function call(name, ...args) {
    return new Promise((res, rej) => {
      const id = ++reqN;
      waiting.set(id, { res, rej });
      try { FM[name](id, ...args); } catch (e) { waiting.delete(id); rej(e); }
    });
  }
  const J = (s, d) => { try { return JSON.parse(s); } catch (e) { return d; } };
  // Kapaklar: Android "https://fm.art/" isteğini yakalıyor; masaüstünde yerel sunucu (window.FM_ART).
  const ART = window.FM_ART || "https://fm.art/";
  /** Köprü çağrısı hata verirse arayüz çökmesin: hatayı kaydet, varsayılanı dön. */
  const safe = (fn, d) => {
    try { return fn(); } catch (e) { showErr((e && e.message) || e); return d; }
  };

  // --- yardımcılar ------------------------------------------------------------------

  const esc = (s) => String(s == null ? "" : s).replace(/[&<>"']/g, (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;", "'": "&#39;" }[c]));
  const pad = (n) => String(n).padStart(2, "0");
  function fmt(sec) {
    sec = Math.max(0, Math.floor(sec || 0));
    const h = Math.floor(sec / 3600), m = Math.floor((sec % 3600) / 60), s = sec % 60;
    return h ? h + ":" + pad(m) + ":" + pad(s) : m + ":" + pad(s);
  }
  function bytes(n) {
    if (n > 1 << 30) return (n / (1 << 30)).toFixed(2) + " GB";
    return Math.round(n / (1 << 20)) + " MB";
  }
  /** Türkçe büyük/küçük ve aksan farkı gözetmeyen arama anahtarı. */
  const norm = (s) => String(s || "").toLocaleLowerCase("tr").replace(/ı/g, "i").normalize("NFD").replace(/[̀-ͯ]/g, "");

  /**
   * Kapak: kitaplıktaki şarkılar telefondaki kopyadan (https://fm.art/…, Kotlin
   * yakalıyor; yoksa bir kez indirip saklıyor). Arama sonuçları doğrudan uzaktan.
   */
  function artHtml(song, remote) {
    let src = "";
    if (song) src = remote ? (song.thumb || "") : ART + encodeURIComponent(song.id) + (song.av ? "?v=" + song.av : "");
    return '<div class="art">' + (src ? '<img loading="lazy" decoding="async" src="' + esc(src) + '" onerror="this.remove()" alt="">' : "") + "</div>";
  }

  /** Liste kapağı (kendi resmin / YT kapağı / ilk şarkı): Kotlin "pl:<id>" isteğini çözüyor. */
  function coverUrl(p) {
    return ART + encodeURIComponent("pl:" + p.id) + "?v=" + (p.coverV || 0);
  }
  function coverHtml(p) {
    return '<div class="art"><img loading="lazy" decoding="async" src="' + esc(coverUrl(p)) + '" onerror="this.remove()" alt=""></div>';
  }

  let toastTimer = 0;
  function toast(text, bad) {
    const t = $("#toast");
    t.textContent = text;
    t.className = "toast is-on" + (bad ? " is-bad" : "");
    clearTimeout(toastTimer);
    toastTimer = setTimeout(() => { t.className = "toast"; }, 1900);
  }

  // --- durum ------------------------------------------------------------------------

  let S = { ready: false };
  let queue = [];
  let qrev = -1, lrev = -1, pyrev = -1, drev = -1, lastIndex = -2;
  let lib = [];
  let prefs = J(safe(() => FM.prefs(), "{}"), {});
  // Masaüstü arayüz modu: "yt" (YouTube Music) ya da "sc" (SoundCloud). Arama, ana sayfa,
  // menü ve çalan sayfası moda göre değişir; kitaplık ve sıra ortak.
  // Açılış: ayarda seçili uygulama (ya da en son kullanılan).
  const START = prefs.startMode === "yt" || prefs.startMode === "sc" ? prefs.startMode : prefs.mode;
  let MODE = HAS_SC && START === "sc" ? "sc" : "yt";
  if (HAS_SC && prefs.mode !== MODE) { prefs.mode = MODE; FM.setPref("mode", MODE); }
  document.documentElement.dataset.mode = MODE;
  /** Şarkı bu modun kaynağından mı (yerel/YouTube → yt, SoundCloud → sc)? */
  const inMode = (x) => (MODE === "sc" ? !!(x.sc || String(x.id || "").startsWith("sc:")) : !(x.sc || String(x.id || "").startsWith("sc:")));
  let tab = "home";
  let playerOpen = false;
  let settingsOpen = false;

  try { $("#ver").textContent = "v" + FM.version(); } catch (e) { /* yok */ }

  // --- ikonlar (SVG; yazı karakterleri küçük ve bulanık görünüyordu) ---
  const ICO = {
    play: '<path d="M7 4.6v14.8c0 .8.9 1.3 1.6.8l11.3-7.4c.6-.4.6-1.3 0-1.7L8.6 3.8C7.9 3.3 7 3.8 7 4.6z" fill="currentColor"/>',
    pause: '<rect x="6" y="4.5" width="4.2" height="15" rx="1" fill="currentColor"/><rect x="13.8" y="4.5" width="4.2" height="15" rx="1" fill="currentColor"/>',
    prev: '<rect x="5" y="5" width="2.6" height="14" rx="1" fill="currentColor"/><path d="M19 6.1v11.8c0 .8-.9 1.3-1.6.8L9.6 13.1a1.3 1.3 0 0 1 0-2.2l7.8-5.6c.7-.5 1.6 0 1.6.8z" fill="currentColor"/>',
    next: '<rect x="16.4" y="5" width="2.6" height="14" rx="1" fill="currentColor"/><path d="M5 6.1v11.8c0 .8.9 1.3 1.6.8l7.8-5.6a1.3 1.3 0 0 0 0-2.2L6.6 5.3C5.9 4.8 5 5.3 5 6.1z" fill="currentColor"/>',
    shuffle: '<g fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M3 7h3.5c2 0 3.2.9 4.3 2.6l2.4 4.8c1.1 1.7 2.3 2.6 4.3 2.6H21"/><path d="M3 17h3.5c1.5 0 2.5-.5 3.4-1.5M14.1 8.5C15 7.5 16 7 17.5 7H21"/><path d="M18 4l3 3-3 3M18 14l3 3-3 3"/></g>',
    repeat: '<g fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M17 2.5l3 3-3 3"/><path d="M4 11.5V10a4.5 4.5 0 0 1 4.5-4.5H20"/><path d="M7 21.5l-3-3 3-3"/><path d="M20 12.5V14a4.5 4.5 0 0 1-4.5 4.5H4"/></g>',
    repeat1: '<g fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M17 2.5l3 3-3 3"/><path d="M4 11.5V10a4.5 4.5 0 0 1 4.5-4.5H20"/><path d="M7 21.5l-3-3 3-3"/><path d="M20 12.5V14a4.5 4.5 0 0 1-4.5 4.5H4"/></g><path d="M11 10.2l1.6-1.2h1v6" fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round"/>',
    heart: '<path d="M12 20s-7.5-4.6-7.5-10.2A4.3 4.3 0 0 1 12 7.2a4.3 4.3 0 0 1 7.5 2.6C19.5 15.4 12 20 12 20z" fill="none" stroke="currentColor" stroke-width="2" stroke-linejoin="round"/>',
    heartOn: '<path d="M12 20s-7.5-4.6-7.5-10.2A4.3 4.3 0 0 1 12 7.2a4.3 4.3 0 0 1 7.5 2.6C19.5 15.4 12 20 12 20z" fill="currentColor" stroke="currentColor" stroke-width="2" stroke-linejoin="round"/>',
    more: '<circle cx="5" cy="12" r="1.9" fill="currentColor"/><circle cx="12" cy="12" r="1.9" fill="currentColor"/><circle cx="19" cy="12" r="1.9" fill="currentColor"/>',
    down: '<path d="M5 9l7 7 7-7" fill="none" stroke="currentColor" stroke-width="2.2" stroke-linecap="round" stroke-linejoin="round"/>',
    up: '<path d="M5 15l7-7 7 7" fill="none" stroke="currentColor" stroke-width="2.2" stroke-linecap="round" stroke-linejoin="round"/>',
    vol: '<path d="M4 9.5v5h3.5L12 19V5L7.5 9.5z" fill="currentColor"/><path d="M15.5 8.5a5 5 0 0 1 0 7M18 6a8.5 8.5 0 0 1 0 12" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round"/>',
    back: '<path d="M19 12H5.5M11 5.5L4.5 12l6.5 6.5" fill="none" stroke="currentColor" stroke-width="2.3" stroke-linecap="round" stroke-linejoin="round"/>',
    fwd: '<path d="M5 12h13.5M13 5.5l6.5 6.5-6.5 6.5" fill="none" stroke="currentColor" stroke-width="2.3" stroke-linecap="round" stroke-linejoin="round"/>',
    close: '<path d="M6 6l12 12M18 6L6 18" fill="none" stroke="currentColor" stroke-width="2.3" stroke-linecap="round"/>',
    dl: '<path d="M12 4v11M6.5 10l5.5 5.5L17.5 10M5 20h14" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="square"/>',
    check: '<path d="M5 12.5l5 5L19.5 7" fill="none" stroke="currentColor" stroke-width="2.2" stroke-linecap="square"/>',
    save: '<path d="M4 6h12M4 11h12M4 16h7M17.5 13v8M13.5 17h8" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="square"/>',
    user: '<path d="M8 3.5h8v8H8zM4 20.5v-6h16v6z" fill="currentColor"/>',
    home: '<path d="M4 11l8-7 8 7v9h-5.5v-6h-5v6H4z" fill="none" stroke="currentColor" stroke-width="2"/>',
    find: '<path d="M4.5 4.5h11v11h-11zM15.5 15.5L20.5 20.5" fill="none" stroke="currentColor" stroke-width="2.2" stroke-linecap="square"/>',
    lib: '<path d="M8 4h12v12H8zM4 8v12h12" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="square"/>',
    mute: '<path d="M4 9.5v5h3.5L12 19V5L7.5 9.5z" fill="currentColor"/><path d="M16 9.5l5 5M21 9.5l-5 5" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round"/>',
  };
  const ico = (n) => '<svg class="ico" viewBox="0 0 24 24" aria-hidden="true">' + ICO[n] + "</svg>";
  /** Düğmenin ikonunu değiştir (aynıysa dokunma; her tikte DOM yenilenmesin). */
  function setIco(el, n) {
    if (!el || el.dataset.ic === n) return;
    el.dataset.ic = n;
    el.innerHTML = ico(n);
  }
  [["#c-shuf", "shuffle"], ["#c-prev", "prev"], ["#c-play", "play"], ["#c-next", "next"], ["#c-rep", "repeat"],
    ["#pb-prev", "prev"], ["#pb-play", "play"], ["#pb-next", "next"], ["#pb-like", "heart"], ["#pb-more", "more"],
    ["#pb-mute", "vol"], ["#pb-rep", "repeat"], ["#pb-shuf", "shuffle"], ["#pb-open", "up"],
    ["#player-close", "down"], ["#player-more", "more"], ["#sheet-more", "more"], ["#sc-play", "play"],
    ["#mini-play", "play"], ["#mini-next", "next"], ["#nav-back", "back"], ["#nav-fwd", "fwd"],
    ["#settings-close", "back"], ["#sheet-back", "back"], ["#lib-q-x", "close"], ["#sc-more", "more"]].forEach(([s, n]) => setIco($(s), n));

  // Yeni telefon arayüzünde ikon, eskisinde kendi yazısı (yt2.css hangisi görünsün seçer).
  [["#sh-play", "play"], ["#sh-shuf", "shuffle"], ["#sh-add", "save"], ["#sh-dl", "dl"], ["#lib-find", "find"],
    ['.bnav [data-tab="home"] .g', "home"], ['.bnav [data-tab="search"] .g', "find"], ['.bnav [data-tab="lib"] .g', "lib"]].forEach(([s, n]) => {
    const b = $(s);
    b.innerHTML = '<span class="y2-o">' + b.innerHTML + '</span><span class="y2-i">' + ico(n) + "</span>";
  });

  // --- sekmeler ----------------------------------------------------------------------

  function go(t) {
    if (t === tab) {
      // Aynı sekmeye tekrar dokun: başa kaydır.
      const pg = $(".view.is-active .page");
      if (pg) pg.scrollTo({ top: 0, behavior: "smooth" });
    }
    tab = t;
    $$(".bnav button[data-tab], #topnav button").forEach((b) => b.setAttribute("aria-selected", String(b.dataset.tab === t)));
    if (t === "feed" && HAS_SC) renderFeed();
    $$(".view").forEach((v) => v.classList.toggle("is-active", v.dataset.view === t));
    if (t === "lib") renderLib();
    if (t === "search") renderSearchState();
    if (t === "home") renderHome();
    renderMini();
  }
  $$(".bnav button[data-tab], #topnav button").forEach((b) => b.addEventListener("click", () => {
    // Alt menü her yerde: açık sayfaları kapatıp sekmeye git.
    closeMenu(); closePlayer(); closeSettings();
    closeSheetAll();
    go(b.dataset.tab);
  }));
  document.addEventListener("click", (e) => {
    const g = e.target.closest("[data-go]");
    if (g) { closePlayer(); closeSettings(); closeSheetAll(); go(g.dataset.go); }
  });

  // --- animasyonlar (ayarlardan: her biri aç/kapa + hız) ------------------------------------

  const ANIMS = [
    { k: "tab", n: "Sekme geçişi", d: "ANA SAYFA · ARA · KİTAPLIK arasında", base: 200 },
    { k: "over", n: "Sayfalar", d: "çalar, ayarlar, liste / sanatçı sayfaları, ayar alt sayfaları", base: 260 },
    { k: "menu", n: "Alt menüler", d: "⋯ menüleri, profil menüsü", base: 220 },
    { k: "modal", n: "Pencereler", d: "isim sorma, onay pencereleri", base: 170 },
    { k: "toast", n: "Bildirimler", d: "alttaki kısa mesajlar", base: 180 },
  ];
  const ANIM_KEY = "fm.anim";
  let anim = {};
  function animDefaults() { const o = {}; ANIMS.forEach((x) => { o[x.k] = { on: true, speed: 1 }; }); return o; }
  try { anim = Object.assign(animDefaults(), JSON.parse(localStorage.getItem(ANIM_KEY) || "{}")); } catch (e) { anim = animDefaults(); }
  /** Bu animasyonun şu anki süresi (ms); kapalıysa 0. */
  function ams(k) {
    const d = ANIMS.find((x) => x.k === k);
    const c = anim[k] || { on: true, speed: 1 };
    return c.on && d ? Math.round(d.base / (Number(c.speed) || 1)) : 0;
  }
  function applyAnim() {
    ANIMS.forEach((x) => document.documentElement.style.setProperty("--t-" + x.k, ams(x.k) + "ms"));
    try { localStorage.setItem(ANIM_KEY, JSON.stringify(anim)); } catch (e) { /* yok */ }
  }
  applyAnim();

  /** Sınıfı kaldırıp yeniden ekle: animasyon baştan oynasın. */
  function replay(el, cls) { el.classList.remove(cls); void el.offsetWidth; el.classList.add(cls); }
  function showOver(el) {
    el._tok = (el._tok || 0) + 1;
    el.hidden = false;
    el.classList.remove("a-out");
    replay(el, "a-in");
  }
  function hideOver(el, instant) {
    const tok = (el._tok = (el._tok || 0) + 1);
    el.classList.remove("a-in");
    const t = instant ? 0 : ams("over");
    if (!t) { el.hidden = true; return; }
    el.classList.add("a-out");
    setTimeout(() => { if (el._tok !== tok) return; el.hidden = true; el.classList.remove("a-out"); }, t);
  }

  /** Tam ekran sayfalar alt menünün (ve mini çaların) üstünde bitsin. */
  const wide = () => DESKTOP && window.matchMedia("(min-width: 900px)").matches;
  function layoutChrome() {
    const mini = $("#mini");
    if (wide()) {
      // Masaüstü: menü solda; sayfalar üst çubuk ile alttaki çalar arasında.
      const r = document.documentElement.style;
      // Kenarlar kesirli piksele denk gelebiliyor: 1 px altlarına taş ki arada ana sayfa görünmesin.
      r.setProperty("--chrome", (!mini.hidden ? Math.floor(window.innerHeight - mini.getBoundingClientRect().top) - 1 : 0) + "px");
      r.setProperty("--top", Math.floor($(".topbar").getBoundingClientRect().bottom) + "px");
      r.removeProperty("--side"); // CSS belirler (SC modunda 0); ölçmek modlar arasında 0'da takılıyordu
      return;
    }
    const top = !mini.hidden ? mini.getBoundingClientRect().top : $(".bnav").getBoundingClientRect().top;
    document.documentElement.style.setProperty("--chrome", Math.max(0, Math.floor(window.innerHeight - top)) + "px");
  }
  window.addEventListener("resize", layoutChrome);
  if (window.ResizeObserver) { const ro = new ResizeObserver(() => layoutChrome()); ro.observe($("#mini")); ro.observe($(".topbar")); }

  // --- tam ekran: çalar ve ayarlar -------------------------------------------------------

  /** "page": şarkının sayfası (SoundCloud parçasıysa SC parça sayfası); "queue": kapak + sıra. */
  let playerView = "page";
  function openPlayer(view) {
    playerView = view || (HAS_SC && MODE === "sc" ? "page" : "queue");
    if (playerOpen) { renderScPage(); renderMini(); return; }
    playerOpen = true;
    openQ(false, true);
    showOver($("#player"));
    if (HAS_SC) renderScPage();
    renderMini();
    $("#now-page").scrollTop = 0;
  }
  function closePlayer(instant) {
    if (!playerOpen) return;
    playerOpen = false;
    hideOver($("#player"), instant === true);
    renderMini();
  }

  // --- yeni telefon arayüzü (YT Music düzeni, yt2.css); AYARLAR → Görünüm'den eskisine dönülür ---------

  const UI_KEY = "fm.ui";
  let uiOld = false;
  try { uiOld = localStorage.getItem(UI_KEY) === "old"; } catch (e) { /* yok */ }
  function y2() { return !DESKTOP && !uiOld && MODE === "yt"; }
  function applyUi() {
    const on = y2();
    document.documentElement.classList.toggle("yt2", on);
    // Sıra ve öneri panelleri: yenide alttan açılan sayfanın içinde, eskide / SC'de her zamanki yerinde.
    const box = on ? $("#np-scroll") : $("#now-page");
    [$("#q-panel"), $("#qs-panel")].forEach((p) => { if (p.parentNode !== box) box.insertBefore(p, on ? null : $("#np-sheet")); });
    openQ(false, true);
    $$("#ui-seg button").forEach((b) => b.setAttribute("aria-pressed", String((b.dataset.v === "old") === uiOld)));
  }
  $("#ui-seg").addEventListener("click", (e) => {
    const b = e.target.closest("button");
    if (!b) return;
    uiOld = b.dataset.v === "old";
    try { localStorage.setItem(UI_KEY, uiOld ? "old" : "new"); } catch (er) { /* yok */ }
    if (uiOld && LIB_MODES.every((m) => m[0] !== libMode)) libMode = "lists";
    applyUi();
    if (sh) renderSheet();
    if (tab === "lib") renderLib();
    layoutChrome();
  });

  /** Çalarda sıra açık mı (bölünmüş görünüm: üstte küçük çalar, altta sıra). */
  let qOpen = false;
  function openQ(open, instant) {
    const pl = $("#player");
    if (open === qOpen && pl.classList.contains("q-open") === open) return;
    qOpen = open;
    const ms = instant || pl.hidden ? 0 : ams("over");
    qShow(ms);
    const parts = ms ? ["#np .np-cover", "#np .np-meta", "#np .np-seek", "#np .ctl"].map((s) => $(s)) : [];
    const from = parts.map((x) => x.getBoundingClientRect());
    pl.classList.toggle("q-open", open);
    // Önce/sonra ölçülür, arası sadece transform ile oynar (her karede yerleşim hesabı yok).
    const to = parts.map((x) => x.getBoundingClientRect());
    parts.forEach((x, i) => {
      const a = from[i], b = to[i], k = i === 0 && b.width ? a.width / b.width : 1;
      x.animate([{ transformOrigin: "0 0", transform: "translate(" + (a.left - b.left) + "px," + (a.top - b.top) + "px) scale(" + k + ")" }, { transformOrigin: "0 0", transform: "none" }],
        { duration: ms, easing: "cubic-bezier(0.2, 0.8, 0.2, 1)" });
    });
    if (open) {
      const cur = $("#queue .is-cur"), sc = $("#np-scroll");
      if (cur && $("#np-sheet").dataset.q !== "sim") sc.scrollTop += cur.getBoundingClientRect().top - sc.getBoundingClientRect().top - 8;
    }
  }
  let qShowT = 0;
  function qShow(ms) {
    clearTimeout(qShowT);
    const pl = $("#player");
    pl.classList.toggle("q-show", qOpen || ms > 0);
    if (!qOpen && ms > 0) qShowT = setTimeout(() => pl.classList.toggle("q-show", qOpen), ms + 40);
  }
  function qTab(k) {
    $("#np-sheet").dataset.q = k;
    $$("#np-tabs button").forEach((b) => b.setAttribute("aria-selected", String(b.dataset.q === k)));
    $("#np-scroll").scrollTop = 0;
  }
  (function queueSheet() {
    const tabs = $("#np-tabs"), box = $("#np-sheet");
    let st = null, at = 0;
    tabs.addEventListener("pointerdown", (e) => {
      st = { y: e.clientY, t: Date.now(), dy: 0, h: box.offsetHeight - tabs.offsetHeight, on: false };
    });
    tabs.addEventListener("pointermove", (e) => {
      if (!st) return;
      st.dy = e.clientY - st.y;
      if (!st.on) {
        if (Math.abs(st.dy) < 8) return;
        st.on = true;
        clearTimeout(qShowT);
        $("#player").classList.add("q-show");
        box.classList.add("is-pull");
        try { tabs.setPointerCapture(e.pointerId); } catch (er) { /* yok */ }
      }
      const y = Math.max(0, Math.min(st.h, (qOpen ? 0 : st.h) + st.dy));
      box.style.transform = "translate3d(0," + y + "px,0)";
    });
    const end = () => {
      if (!st) return;
      const s0 = st;
      st = null;
      if (!s0.on) return;
      at = Date.now();
      box.classList.remove("is-pull");
      box.style.transform = "";
      const fast = Math.abs(s0.dy) / Math.max(1, Date.now() - s0.t) > 0.4;
      const want = Math.abs(s0.dy) > (fast ? 20 : s0.h * 0.3) ? s0.dy < 0 : qOpen;
      if (want !== qOpen) openQ(want); else qShow(ams("over"));
    };
    tabs.addEventListener("pointerup", end);
    tabs.addEventListener("pointercancel", end);
    tabs.addEventListener("click", (e) => {
      if (Date.now() - at < 350) return;
      const b = e.target.closest("[data-q]");
      if (!b) { openQ(!qOpen); return; }
      if (qOpen && box.dataset.q === b.dataset.q) { openQ(false); return; }
      qTab(b.dataset.q);
      openQ(true);
    });
  })();

  /** Çalardaki düğme sırası: beğen, listeye ekle, indir, sanatçı. */
  let npActs = "";
  function renderNpActs(c) {
    const key = c ? [c.id, c.liked, c.dl, c.local, c.artist].join("|") : "";
    if (key === npActs) return;
    npActs = key;
    $("#np-acts").hidden = !c;
    if (!c) return;
    const set = (k, i, t, on) => {
      const b = $('#np-acts [data-np="' + k + '"]');
      b.innerHTML = ico(i) + "<span>" + t + "</span>";
      b.setAttribute("aria-pressed", String(!!on));
    };
    set("like", c.liked ? "heartOn" : "heart", "BEĞEN", c.liked);
    set("save", "save", "KAYDET");
    set("dl", c.dl ? "check" : "dl", c.dl ? "İNDİRİLDİ" : "İNDİR", c.dl);
    set("artist", "user", "SANATÇI");
    $('#np-acts [data-np="dl"]').hidden = !!c.local;
    $('#np-acts [data-np="artist"]').hidden = !!c.local || !c.artist;
  }
  $("#np-acts").addEventListener("click", (e) => {
    const b = e.target.closest("[data-np]");
    const c = S.cur;
    if (!b || !c) return;
    const k = b.dataset.np;
    if (k === "like") { FM.remember(JSON.stringify([c])); FM.like(c.id, !c.liked); toast(c.liked ? "beğeni kaldırıldı" : "♥ beğenildi"); setTimeout(poll, 120); }
    if (k === "save") pickList([c]);
    if (k === "dl") { if (c.dl) toast("zaten indirili"); else toast(FM.download(JSON.stringify([c])) ? "↓ indiriliyor" : "zaten indiriliyor"); }
    if (k === "artist") openArtistByName(c.artist);
  });

  let setPage = null;
  /** Kitaplıktan doğrudan açılan alt sayfa: geri, ayarlar listesine değil kitaplığa döner. */
  let setDirect = false;
  function openStats() {
    if (settingsOpen && setPage === "stats") return;
    openSettings();
    setDirect = true;
    openSub("stats");
  }
  $("#lib-stats").addEventListener("click", openStats);
  function openSettings() {
    settingsOpen = true;
    setDirect = false;
    showOver($("#settings"));
    showSetMenu(false);
    renderPrefs(); renderDownloads(); renderStats(); renderAccount(); renderAnim();
  }
  function closeSettings() {
    if (!settingsOpen) return;
    settingsOpen = false;
    hideOver($("#settings"));
  }
  /** Ayarlar: her işlemin kendi sayfası. */
  function openSub(k) {
    setPage = k;
    const t = $('#set-menu [data-open="' + k + '"] b');
    $("#settings-title").textContent = t ? (t.closest("button").dataset.title || t.textContent.toLocaleUpperCase("tr")) : k === "stats" ? "İSTATİSTİKLER" : "AYARLAR";
    $("#set-menu").hidden = true;
    $$("#settings .sp").forEach((p) => { p.hidden = p.dataset.sp !== k; });
    const p = $('#settings .sp[data-sp="' + k + '"]');
    if (p) replay(p, "a-in");
    $("#settings .page").scrollTop = 0;
    if (k === "log") pollLogs();
    if (k === "dl") { renderDownloads(); renderStats(); renderDirs(); }
    if (k === "local") renderDirs();
    if (k === "acct") { renderAccount(); renderSc(); }
    if (k === "anim") renderAnim();
    if (k === "discord") pollDiscord();
    if (k === "stats") { renderListening(); renderSync(); }
  }
  function showSetMenu(animate) {
    setPage = null;
    $("#settings-title").textContent = "AYARLAR";
    $$("#settings .sp").forEach((p) => { p.hidden = true; });
    const m = $("#set-menu");
    m.hidden = false;
    $("#settings .page").scrollTop = 0;
    if (animate) replay(m, "a-in");
  }
  $("#set-menu").addEventListener("click", (e) => {
    const t = e.target.closest("[data-open]");
    if (t) openSub(t.dataset.open);
  });
  $("#player-close").addEventListener("click", () => closePlayer());
  $("#settings-close").addEventListener("click", () => { if (setPage && !setDirect) showSetMenu(true); else closeSettings(); });
  $("#gear").addEventListener("click", openSettings);

  // Çaları aşağı çekerek kapat (sayfa en üstteyken); sayfa kaymışsa elle kaydır.
  (function pullToClose() {
    const pl = $("#player");
    const page = $("#now-page");
    let st = null;
    pl.addEventListener("pointerdown", (e) => {
      if (!e.target.closest(".over-head, .np") || e.target.closest("input, button")) return;
      st = { x: e.clientX, y: e.clientY, dy: 0, mode: null, s0: page.scrollTop, head: !!e.target.closest(".over-head") };
    });
    pl.addEventListener("pointermove", (e) => {
      if (!st) return;
      const dx = e.clientX - st.x, dy = e.clientY - st.y;
      if (!st.mode) {
        if (Math.abs(dy) < 10 || Math.abs(dy) < Math.abs(dx)) { if (Math.abs(dx) > 14) st = null; return; }
        // Başlıktan çekmek her zaman kapatır; kapaktan çekmek sadece sayfa en üstteyken.
        st.mode = st.head ? (dy > 0 ? "pull" : "none") : (st.s0 > 0 || dy < 0 ? "scroll" : "pull");
        // Yeni arayüz: yukarı çek → sıra açılır; sıra açıkken aşağı çek → sıra kapanır.
        if (y2() && (dy < 0 || qOpen)) { const up = dy < 0; st = null; if (up !== qOpen) openQ(up); return; }
        if (st.mode === "none") { st = null; return; }
        if (st.mode === "pull") pl.classList.add("is-pull");
      }
      if (st.mode === "scroll") { page.scrollTop = st.s0 - dy; return; }
      st.dy = Math.max(0, dy);
      pl.style.transform = "translateY(" + st.dy + "px)";
    });
    const end = () => {
      if (!st) return;
      const s0 = st;
      st = null;
      if (s0.mode !== "pull") return;
      pl.classList.remove("is-pull");
      pl.classList.add("pull-back");
      if (s0.dy > 110) {
        pl.style.transform = "translateY(100%)";
        setTimeout(() => { pl.classList.remove("pull-back"); pl.style.transform = ""; closePlayer(true); }, 200);
      } else {
        pl.style.transform = "";
        setTimeout(() => pl.classList.remove("pull-back"), 220);
      }
    };
    pl.addEventListener("pointerup", end);
    pl.addEventListener("pointercancel", end);
  })();
  $("#player-more").addEventListener("click", () => (y2() && S.cur ? openSongMenu(S.cur, { kind: "now" }) : menu({
    title: "SIRA",
    sub: queue.length + " şarkı",
    items: [
      { g: "⤮", t: "Sıradakileri karıştır", fn: () => $("#c-shuf").click() },
      { g: "≡", t: "Sırayı liste olarak kaydet", fn: () => $("#q-save").click() },
      { g: "✕", t: "Sırayı temizle", danger: true, fn: () => $("#q-clear").click() },
    ],
  })));

  // Android geri tuşu: önce açık pencere, sonra ana sekme; en son uygulama arka plana.
  window.onBack = () => {
    if ($(".modal:not(.a-out)")) { closeModal($(".modal:not(.a-out)")); return true; }
    if ($(".scrim:not(.a-out)")) { closeMenu(); return true; }
    if (!$("#sheet").hidden) { closeSheet(); return true; }
    if (playerOpen && qOpen) { openQ(false); return true; }
    if (playerOpen) { closePlayer(); return true; }
    if (settingsOpen && setPage && !setDirect) { showSetMenu(true); return true; }
    if (settingsOpen) { closeSettings(); return true; }
    if (tab !== "home") { go("home"); return true; }
    return false;
  };

  // --- sıraya ekleme ---------------------------------------------------------------

  const MODE_TOAST = {
    now: "▶ çalıyor",
    next: "↳ sıradaki",
    end: "＋ sıraya eklendi",
    replace: "▶ sıra yenilendi",
    shuffle: "⤮ karışık çalıyor",
  };
  function enqueue(songs, mode, start) {
    if (!songs || !songs.length) return;
    const n = FM.enqueue(JSON.stringify(songs), mode, start || 0);
    const what = songs.length > 1 ? n + " şarkı " : "";
    toast((mode === "end" || mode === "next") && songs.length > 1 ? what + MODE_TOAST[mode] : MODE_TOAST[mode]);
    setTimeout(poll, 120);
  }
  function tapSong(song, ctx) {
    // Ana sayfa ve aramada: sıra tamamen o şarkı olur (öneriler açıksa arkası kendiliğinden gelir).
    if (ctx && (ctx.kind === "home" || ctx.kind === "search")) { enqueue([song], "replace"); return; }
    // Sıra hâlâ bu listeyse (sırası değişmemiş): sırada o şarkıya geç.
    const list = ctx && (ctx.list || ctx.items);
    if (list && list.length && queue.length === list.length && ctx.k >= 0 && ctx.k < list.length &&
        list[ctx.k] && list[ctx.k].id === song.id && queue.every((q, i) => q.id === (list[i] || {}).id)) {
      FM.jump(ctx.k);
      setTimeout(poll, 100);
      return;
    }
    enqueue([song], prefs.tap || "now");
  }

  // --- şarkı satırları (kitaplık, arama, liste) -----------------------------------------------

  /**
   * opts: { remote, handle, ctx:{ kind, pid } }
   * Satırlar liste öğesine bağlanan dizideki sıra numarasını (data-k) taşıyor.
   */
  function songRow(s, k, opts) {
    const o = opts || {};
    const off = !S.online && !s.dl;
    const meta = [];
    if (s.dl) meta.push(s.local ? '<span class="dl">◆</span>' : '<span class="dl">↓</span>');
    if (s.liked) meta.push('<span class="lk">♥</span>');
    if (o.sub) meta.push(esc(o.sub));
    else {
      meta.push(esc(s.artist || "—"));
      if (s.views) meta.push(esc(s.views));
      if (s.album) meta.push(esc(s.album));
      if (s.dur) meta.push(fmt(s.dur));
    }
    return '<div class="row' + (off ? " is-nope" : "") + '" data-k="' + k + '">' +
      (o.handle ? '<span class="handle">≡</span>' : "") +
      artHtml(s, o.remote) +
      '<div class="t"><div class="nm">' + esc(s.title) + '</div><div class="ar">' + meta.join(" · ") + "</div></div>" +
      '<button class="add" type="button" data-act="add" aria-label="sıraya ekle">＋</button>' +
      '<button class="more" type="button" data-act="more" aria-label="menü">⋯</button>' +
      "</div>";
  }

  /** Bir listeye satır davranışı: dokun / ＋ / ⋯ / uzun bas. */
  function bindSongList(el, getItems, getCtx, sel, attr) {
    sel = sel || ".row";
    attr = attr || "k";
    let lp = null, lpFired = false;
    const rowMenu = (row) => {
      const it = getItems()[Number(row.dataset[attr])];
      if (it && it.kind === "pl") { openListMenu(it.id); return true; }
      if (it && it.kind === "song" || it && !it.kind) { openSongMenu(it, Object.assign({ k: Number(row.dataset[attr]), items: getItems() }, getCtx ? getCtx() : {})); return true; }
      return false;
    };
    el.addEventListener("pointerdown", (e) => {
      if (e.button !== 0) return;
      const row = e.target.closest(sel);
      if (!row || e.target.closest(".handle, [data-act]")) return;
      lpFired = false;
      const x = e.clientX, y = e.clientY;
      lp = { x, y, t: setTimeout(() => {
        lpFired = true;
        rowMenu(row);
      }, 520) };
    });
    const cancel = (e) => {
      if (!lp) return;
      if (e.type === "pointermove" && Math.hypot(e.clientX - lp.x, e.clientY - lp.y) < 10) return;
      clearTimeout(lp.t); lp = null;
    };
    el.addEventListener("pointermove", cancel);
    el.addEventListener("pointerup", cancel);
    el.addEventListener("pointercancel", cancel);
    el.addEventListener("contextmenu", (e) => {
      const row = e.target.closest(sel);
      if (!row) return;
      ctxAt = { x: e.clientX, y: e.clientY };
      if (rowMenu(row)) { e.preventDefault(); e.stopPropagation(); }
      ctxAt = null;
    });
    attachSwipe(el, "＋ SIRAYA", (row) => {
      const it = getItems()[Number(row.dataset[attr])];
      if (it && (it.kind === "song" || !it.kind)) enqueue([it], "end");
    });
    el.addEventListener("click", (e) => {
      if (lpFired) { lpFired = false; return; }
      if (Date.now() - (el._swipeAt || 0) < 350) return;
      const row = e.target.closest(sel);
      if (!row || e.target.closest(".handle")) return;
      const k = Number(row.dataset[attr]);
      const items = getItems();
      const it = items[k];
      if (!it) return;
      const ctx = Object.assign({ k, items }, getCtx ? getCtx() : {});
      if (it.kind === "list") { openYtList(it.list || it.url, it.title, it.thumb); return; }
      if (it.kind === "artist") { openArtist(it.artist, it.title, it.thumb); return; }
      if (it.kind === "pl") { openPlaylist(it.id); return; }
      const act = e.target.closest("[data-act]")?.dataset.act;
      if (act === "add") { if (ctx.onAdd) ctx.onAdd(it, k); else enqueue([it], "end"); }
      else if (act === "more") openSongMenu(it, ctx);
      else tapSong(it, ctx);
    });
  }

  /**
   * Satırı soldan sağa kaydır → onGo(row). Dikey kaydırma bozulmasın diye
   * sadece belirgin yatay harekette devreye girer. Yatay kayan rafların içinde kapalı.
   */
  function attachSwipe(listEl, label, onGo) {
    let st = null;
    listEl.addEventListener("pointerdown", (e) => {
      const row = e.target.closest(".row");
      if (!row || row.closest(".hscroll") || e.target.closest(".handle, input")) return;
      st = { row, x: e.clientX, y: e.clientY, dx: 0, on: false };
    });
    listEl.addEventListener("pointermove", (e) => {
      if (!st) return;
      const dx = e.clientX - st.x, dy = e.clientY - st.y;
      if (!st.on) {
        if (Math.abs(dy) > 12 && Math.abs(dy) > Math.abs(dx)) { st = null; return; }
        if (dx < 14 || dx < Math.abs(dy) * 1.4) return;
        st.on = true;
        st.hint = document.createElement("div");
        st.hint.className = "swipe-hint";
        st.hint.textContent = label;
        st.row.prepend(st.hint);
        st.row.classList.add("is-swiping");
        listEl._swipeAt = Date.now();
      }
      st.dx = Math.max(0, dx);
      const w = st.row.offsetWidth;
      const shown = st.dx < 90 ? st.dx : 90 + (st.dx - 90) * 0.35;
      [...st.row.children].forEach((c) => { if (c !== st.hint) c.style.transform = "translateX(" + Math.min(shown, w * 0.6) + "px)"; });
      st.hint.classList.toggle("is-go", st.dx >= 90);
    });
    const end = () => {
      if (!st) return;
      const s0 = st;
      st = null;
      if (!s0.on) return;
      listEl._swipeAt = Date.now();
      const kids = [...s0.row.children].filter((c) => c !== s0.hint);
      kids.forEach((c) => { c.style.transition = "transform 0.18s ease-out"; c.style.transform = ""; });
      setTimeout(() => {
        kids.forEach((c) => { c.style.transition = ""; });
        if (s0.hint) s0.hint.remove();
        s0.row.classList.remove("is-swiping");
      }, 190);
      if (s0.dx >= 90) onGo(s0.row);
    };
    listEl.addEventListener("pointerup", end);
    listEl.addEventListener("pointercancel", end);
  }

  /** ≡ tutamacından sürükleyerek sıralama. onMove(from, to). */
  function makeDraggable(listEl, onMove) {
    listEl.addEventListener("pointerdown", (e) => {
      const h = e.target.closest(".handle");
      if (!h) return;
      const row = h.closest(".row");
      const rows = $$(".row", listEl);
      const from = rows.indexOf(row);
      if (from < 0) return;
      e.preventDefault();
      const H = row.offsetHeight;
      const scroller = listEl.closest(".np-scroll, .page, .sheet-body") || document.scrollingElement;
      const y0 = e.clientY, s0 = scroller.scrollTop;
      let to = from, lastY = y0, raf = 0;
      listEl.classList.add("is-dragging");
      row.classList.add("is-drag");
      try { h.setPointerCapture(e.pointerId); } catch (err) { /* yok */ }

      const layout = () => {
        const dy = lastY - y0 + (scroller.scrollTop - s0);
        row.style.transform = "translateY(" + dy + "px)";
        to = Math.max(0, Math.min(rows.length - 1, from + Math.round(dy / H)));
        rows.forEach((r, i) => {
          if (r === row) return;
          let sh = 0;
          if (from < to && i > from && i <= to) sh = -H;
          if (from > to && i < from && i >= to) sh = H;
          r.style.transform = sh ? "translateY(" + sh + "px)" : "";
        });
      };
      // Kenara yaklaşınca kendiliğinden kaydır.
      const auto = () => {
        const r = scroller.getBoundingClientRect();
        const edge = 56;
        let v = 0;
        if (lastY < r.top + edge) v = -Math.ceil((r.top + edge - lastY) / 6);
        else if (lastY > r.bottom - edge) v = Math.ceil((lastY - (r.bottom - edge)) / 6);
        if (v) { scroller.scrollTop += v; layout(); }
        raf = requestAnimationFrame(auto);
      };
      raf = requestAnimationFrame(auto);
      const move = (ev) => { lastY = ev.clientY; layout(); };
      const up = () => {
        cancelAnimationFrame(raf);
        h.removeEventListener("pointermove", move);
        h.removeEventListener("pointerup", up);
        h.removeEventListener("pointercancel", up);
        rows.forEach((r) => { r.style.transform = ""; });
        row.classList.remove("is-drag");
        listEl.classList.remove("is-dragging");
        if (to !== from) onMove(from, to);
      };
      h.addEventListener("pointermove", move);
      h.addEventListener("pointerup", up);
      h.addEventListener("pointercancel", up);
    });
  }

  // --- ÇALAN ---------------------------------------------------------------------------------

  let seeking = false;
  let npId = null;

  /** Sanatçı adından sanatçı sayfası: YouTube Music'te sanatçıyı arayıp ilk eşleşeni aç. */
  function openArtistByName(name) {
    const first = String(name || "").split(/,| & | ve | x | feat\.? | ft\.? /i)[0].trim();
    if (!first || first === "—") return;
    if (!S.online) { toast("internet yok", true); return; }
    toast("⌕ " + first);
    call("search", first, "artists", S.cur && S.cur.sc ? "sc" : "yt").then((arr) => {
      const list = (arr || []).filter((x) => x.kind === "artist");
      if (!list.length) { toast("sanatçı bulunamadı", true); return; }
      const want = norm(first);
      const hit = list.find((x) => norm(x.title) === want) || list[0];
      closePlayer(true);
      openArtist(hit.artist, hit.title, hit.thumb);
    }).catch((e) => toast("sanatçı açılamadı: " + e.message, true));
  }
  $("#np-artist").addEventListener("click", () => {
    if (S.cur && !S.cur.local) openArtistByName(S.cur.artist);
  });

  function renderNow() {
    const c = S.cur;
    const np = $("#np");
    np.classList.toggle("is-on", !!S.playing);
    if ((c && c.id) !== npId) {
      npId = c ? c.id : null;
      $("#np-art").outerHTML = artHtml(c, false).replace('<div class="art">', '<div class="art" id="np-art">');
      $("#np-title").textContent = c ? c.title : "sıra boş";
      $("#np-artist").textContent = c ? (c.artist || "—") : "";
      $("#np-artist").classList.toggle("is-link", !!(c && !c.local && c.artist));
    }
    const badges = [];
    if (c) {
      if (c.local) badges.push('<span class="badge">YEREL</span>');
      else if (c.dl) badges.push('<span class="badge">↓ İNDİRİLDİ</span>');
      else if (!S.online) badges.push('<span class="badge red">ÇEVRİMİÇİ GEREK</span>');
      else badges.push('<span class="badge">AKIŞ</span>');
      if (S.state === 2 && S.want) badges.push('<span class="badge red">YÜKLENİYOR…</span>');
      if (c.liked) badges.push('<span class="badge red lk">♥</span>');
    }
    const bh = badges.join("");
    if ($("#np-badges").innerHTML !== bh) $("#np-badges").innerHTML = bh;

    renderNpActs(c);

    const playing = S.want && S.state !== 4 && S.count > 0;
    const pb = $("#c-play");
    setIco(pb, playing ? "pause" : "play");
    pb.classList.toggle("is-on", !!S.playing);

    const dur = (S.dur || 0) / 1000, pos = (S.pos || 0) / 1000;
    if (!seeking) {
      const v = dur > 0 ? Math.round((pos / dur) * 1000) : 0;
      const sk = $("#np-seek");
      sk.value = v;
      sk.style.setProperty("--p", v / 10 + "%");
      $("#np-pos").textContent = fmt(pos);
    }
    $("#np-dur").textContent = fmt(dur || (c && c.dur) || 0);

    const rep = $("#c-rep");
    rep.setAttribute("aria-pressed", String(S.repeat > 0));
    setIco(rep, S.repeat === 1 ? "repeat1" : "repeat");
  }

  $("#np-seek").addEventListener("input", (e) => {
    seeking = true;
    const v = Number(e.target.value);
    e.target.style.setProperty("--p", v / 10 + "%");
    $("#np-pos").textContent = fmt(((S.dur || 0) / 1000) * (v / 1000));
  });
  $("#np-seek").addEventListener("change", (e) => {
    FM.seek(((S.dur || 0) * Number(e.target.value)) / 1000);
    setTimeout(() => { seeking = false; }, 300);
  });
  $("#c-play").addEventListener("click", () => { FM.toggle(); setTimeout(poll, 100); });
  $("#c-next").addEventListener("click", () => { FM.next(); setTimeout(poll, 100); });
  $("#c-prev").addEventListener("click", () => { FM.prev(); setTimeout(poll, 100); });
  $("#c-rep").addEventListener("click", () => {
    FM.repeat();
    const nxt = { 0: "tekrar: tüm sıra", 2: "tekrar: tek şarkı", 1: "tekrar: kapalı" }[S.repeat || 0];
    toast(nxt);
    setTimeout(poll, 100);
  });
  $("#c-shuf").addEventListener("click", () => {
    if (queue.length - (S.index + 1) < 2) { toast("karıştıracak kadar şarkı yok"); return; }
    FM.shuffleUpcoming();
    toast("⤮ sıradakiler karıştırıldı");
    setTimeout(poll, 150);
  });

  // --- SIRA ------------------------------------------------------------------------------------

  function renderQueue() {
    const el = $("#queue");
    $("#q-count").textContent = queue.length + " şarkı";
    if (!queue.length) {
      setHtml(el, '<div class="empty-box">sıra boş</div>');
      lastIndex = -2;
      return;
    }
    let h = "";
    queue.forEach((s) => {
      const off = !S.online && !s.dl;
      const cls = "row" + (off ? " is-nope" : "");
      const meta = [];
      if (s.dl) meta.push(s.local ? '<span class="dl">◆</span>' : '<span class="dl">↓</span>');
      meta.push(esc(s.artist || "—"));
      if (s.dur) meta.push(fmt(s.dur));
      h += '<div class="' + cls + '">' +
        '<span class="handle">≡</span>' +
        '<span class="num"></span>' +
        artHtml(s, false) +
        '<div class="t"><div class="nm">' + esc(s.title) + '</div><div class="ar">' + meta.join(" · ") + "</div></div>" +
        '<button class="rm" type="button" data-act="rm" aria-label="çıkar">✕</button></div>';
    });
    setHtml(el, h);
    lastIndex = -2;
    markQueue();
  }

  /** Sadece çalan şarkı değiştiyse: listeyi baştan çizmeden sınıfları güncelle. */
  function markQueue() {
    if (lastIndex === S.index) return;
    lastIndex = S.index;
    $$("#queue .row").forEach((r, i) => {
      r.dataset.i = i;
      r.classList.toggle("is-cur", i === S.index);
      r.classList.toggle("is-past", i < S.index);
      $(".num", r).textContent = i === S.index ? "▶" : pad(i + 1);
    });
  }

  attachSwipe($("#queue"), "↳ SIRADAKİ YAP", (row) => queueNext(Number(row.dataset.i)));
  function queueNext(i) {
    const to = S.index + 1;
    if (i === S.index || i === to) { toast("zaten sırada"); return; }
    FM.move(i, i < S.index ? S.index : to);
    queue.splice(i < S.index ? S.index : to, 0, queue.splice(i, 1)[0]);
    if (i < S.index) S.index--;
    renderQueue();
    toast("↳ sıradaki");
  }
  $("#queue").addEventListener("click", (e) => {
    if (Date.now() - ($("#queue")._swipeAt || 0) < 350) return;
    const row = e.target.closest(".row");
    if (!row || e.target.closest(".handle")) return;
    const i = Number(row.dataset.i);
    if (e.target.closest("[data-act=rm]")) {
      const s = queue[i];
      FM.remove(i);
      queue.splice(i, 1);
      if (i < S.index) S.index--;
      renderQueue();
      toast("✕ çıkarıldı: " + (s ? s.title : ""));
      return;
    }
    if (i === S.index) { FM.toggle(); return; }
    FM.jump(i);
    setTimeout(poll, 100);
  });
  makeDraggable($("#queue"), (from, to) => {
    FM.move(from, to);
    // İyimser: hemen yerinde göster, sonra Kotlin'den gelen ile tazelenir.
    queue.splice(to, 0, queue.splice(from, 1)[0]);
    if (S.index === from) S.index = to;
    else if (from < S.index && to >= S.index) S.index--;
    else if (from > S.index && to <= S.index) S.index++;
    renderQueue();
  });

  $("#q-clear").addEventListener("click", () => {
    if (!queue.length) return;
    const upcoming = queue.length - (S.index + 1);
    menu({
      title: "SIRAYI TEMİZLE",
      items: [
        upcoming > 0 && { g: "⇣", t: "Sadece sıradakileri sil", sub: upcoming + " şarkı", fn: () => { FM.clearUpcoming(); toast("sıradakiler silindi"); } },
        { g: "✕", t: "Tüm sırayı sil", danger: true, fn: () => { FM.clearQueue(); toast("sıra temizlendi"); } },
      ],
    });
  });
  $("#q-save").addEventListener("click", () => {
    if (!queue.length) { toast("sıra boş"); return; }
    ask("SIRAYI LİSTE OLARAK KAYDET", "sıra " + new Date().toLocaleDateString("tr-TR"), (name) => {
      FM.saveQueue(name);
      toast("≡ kaydedildi: " + name);
    });
  });

  // --- mini çalar -------------------------------------------------------------------------------

  let miniId = null;
  function renderMini() {
    const m = $("#mini");
    const c = S.cur;
    const wasHidden = m.hidden;
    // Masaüstünde çalar çubuğu "şu an çalıyor" açıkken de görünür (kontroller elinin altında).
    m.hidden = (playerOpen && !wide()) || !c;
    m.classList.toggle("is-open", playerOpen);
    if (m.hidden !== wasHidden || !renderMini.laid) { renderMini.laid = true; layoutChrome(); }
    if (m.hidden) return;
    if (c.id !== miniId) {
      miniId = c.id;
      $("#mini-art").outerHTML = artHtml(c, false).replace('<div class="art">', '<div class="art" id="mini-art">');
      $("#mini-title").textContent = c.title;
      $("#mini-artist").textContent = c.artist || "—";
    }
    const playing = S.want && S.state !== 4;
    const b = $("#mini-play");
    setIco(b, playing ? "pause" : "play");
    b.classList.toggle("is-on", !!S.playing);
    $("#mini-prog").style.transform = "scaleX(" + (S.dur ? Math.min(1, S.pos / S.dur).toFixed(4) : 0) + ")";
    if (DESKTOP) renderBar(c, playing);
  }
  // Yeni arayüz: mini çaları yana kaydır → önceki / sonraki, yukarı → çalar.
  (function miniSwipe() {
    const m = $("#mini");
    let st = null, at = 0;
    m.addEventListener("pointerdown", (e) => { st = y2() && !e.target.closest("button") ? { x: e.clientX, y: e.clientY, id: S.cur && S.cur.id } : null; });
    m.addEventListener("pointermove", (e) => {
      if (!st) return;
      const dx = e.clientX - st.x, dy = e.clientY - st.y;
      if (dy < -24 && -dy > Math.abs(dx)) { st = null; at = Date.now(); openPlayer(); return; }
      if (Math.abs(dx) > 10) $(".t", m).style.transform = "translateX(" + dx * 0.6 + "px)";
      st.dx = dx;
    });
    const end = (e) => {
      if (!st) return;
      const dx = st.dx || 0;
      st = null;
      $(".t", m).style.transform = "";
      if (Math.abs(dx) > 10) at = Date.now();
      if (e.type === "pointerup" && Math.abs(dx) > 70) { if (dx < 0) FM.next(); else FM.prev(); setTimeout(poll, 100); }
    };
    m.addEventListener("pointerup", end);
    m.addEventListener("pointercancel", end);
    m.addEventListener("click", (e) => { if (Date.now() - at < 350) { e.stopImmediatePropagation(); e.preventDefault(); } }, true);
  })();
  $("#mini").addEventListener("click", (e) => {
    if (e.target.closest("#mini-play")) { FM.toggle(); setTimeout(poll, 100); return; }
    if (e.target.closest("#mini-next")) { FM.next(); setTimeout(poll, 100); return; }
    // Masaüstü çalar çubuğu: düğmeler kendi işini yapar; şarkı adı/kapak → şarkının sayfası
    // (SC parçası → SC parça sayfası), boş bir yer → sıra. Açık olan görünüme tekrar dokun → kapat.
    if (DESKTOP && wide()) {
      if (e.target.closest("button, input, .pb-ctl, .pb-seek, .pb-vol")) return;
      const view = e.target.closest("#mini-art, .t .nm, .t .ar") ? "page" : "queue";
      if (playerOpen && playerView === view) closePlayer(); else openPlayer(view);
      return;
    }
    if (playerOpen) closePlayer(); else openPlayer();
  });

  // --- ANA SAYFA -------------------------------------------------------------------------------------

  const store = {
    get(k) { try { return localStorage.getItem(k); } catch (e) { return null; } },
    set(k, v) { try { localStorage.setItem(k, v); } catch (e) { /* yok */ } },
  };
  // Moda göre ana sayfa önbelleği: {at, acct, data:[{title, strap, rows, items}]}
  const homes = { yt: J(store.get("fm.home"), null), sc: J(store.get("fm.home.sc"), null) };
  let homeBusy = false;
  let homeItems = [];

  /** YT Music ana sayfası (girişliyse sana özel). 20 dk'da bir tazelenir. */
  /** YT ruh hali düğmesi (Enerjik, Antrenman…): {params, data}; null = normal ana sayfa. */
  let homeChip = null;
  $("#home").addEventListener("click", (e) => {
    const all = e.target.closest("[data-playall]");
    if (all) {
      e.stopPropagation();
      enqueue($$("[data-h]", all.closest(".hs")).map((x) => homeItems[Number(x.dataset.h)]), "replace");
      return;
    }
    const b = e.target.closest("[data-mood]");
    if (!b) return;
    e.stopPropagation();
    const p = b.dataset.mood;
    if (homeChip && homeChip.params === p) { homeChip = null; renderHome(); return; }
    homeChip = { params: p, data: null };
    renderHome();
    spinner($("#home-spin"), true);
    call("home", "yt", p).then((d) => { if (homeChip && homeChip.params === p) { homeChip.data = d || []; renderHome(); } })
      .catch((er) => { toast("açılamadı: " + er.message, true); homeChip = null; renderHome(); })
      .finally(() => spinner($("#home-spin"), false));
  }, true);

  function loadHome(force) {
    if (!S.online || homeBusy) return;
    const m = MODE;
    const logged = !!(m === "sc" ? sc.loggedIn : acct.loggedIn);
    const h0 = homes[m];
    const fresh = h0 && Date.now() - h0.at < 20 * 60e3 && h0.acct === logged;
    if (!force && fresh) return;
    homeBusy = true;
    if (!h0 || force) spinner($("#home-spin"), true);
    call("home", m, "").then((d) => {
      homes[m] = { at: Date.now(), acct: logged, data: d || [] };
      store.set(m === "sc" ? "fm.home.sc" : "fm.home", JSON.stringify(homes[m]));
      if (tab === "home" && MODE === m) renderHome();
    }).catch((e) => {
      if (force) toast("ana sayfa alınamadı: " + e.message, true);
    }).finally(() => {
      homeBusy = false;
      spinner($("#home-spin"), false);
    });
  }

  function itemArt(it) {
    let src = "";
    if (it.kind === "pl") src = coverUrl(it);
    else if (it.kind === "list") src = it.thumb || "";
    else src = it.known ? ART + encodeURIComponent(it.id) + (it.av ? "?v=" + it.av : "") : (it.thumb || "");
    return '<div class="art">' + (src ? '<img loading="lazy" decoding="async" src="' + esc(src) + '" onerror="this.remove()" alt="">' : "") + "</div>";
  }

  function renderHome() {
    const el = $("#home");
    const byId = new Map(lib.map((x) => [x.id, x]));
    const known = (x) => (byId.has(x.id) ? Object.assign({}, x, byId.get(x.id), { kind: "song", known: true }) : x);
    const now = Date.now();
    const mlib = HAS_SC ? lib.filter(inMode) : lib;
    const played = mlib.filter((x) => x.playedAt > 0);
    const recent = played.slice().sort((a, b) => b.playedAt - a.playedAt).slice(0, 20);
    const top = played.slice().sort((a, b) => (b.plays || 0) - (a.plays || 0) || b.playedAt - a.playedAt).slice(0, 27);
    const forgotten = mlib.filter((x) => (x.liked || (x.plays || 0) >= 3) && (!x.playedAt || now - x.playedAt > 14 * 864e5))
      .sort((a, b) => (b.plays || 0) - (a.plays || 0)).slice(0, 20);
    const fresh = mlib.slice().sort((a, b) => b.addedAt - a.addedAt).slice(0, 20);
    const pls = J(FM.playlists(), []).filter((p) => !HAS_SC || (MODE === "sc" ? p.sc : !p.sc));
    const hm = homes[MODE];
    // YT: ruh hali düğmesi seçiliyse onun süzdüğü ana sayfa; ilk öğe düğmelerin kendisi.
    const raw = (S.online && (MODE === "yt" && homeChip && homeChip.data ? homeChip.data : hm && hm.data)) || [];
    const moods = (((hm && hm.data) || []).find((x) => x.chips) || {}).chips || [];
    const yt = raw.filter((x) => !x.chips);
    const SRC = MODE === "sc" ? "SC" : "YT";
    const mine = (arr) => arr.map((x) => Object.assign({}, x, { kind: "song", known: true }));

    const secs = [];
    if (!yt.length && top.length) secs.push({ title: "Hızlı seçim", strap: "en çok dinlediklerin", style: DESKTOP ? "cards" : "grid", items: mine(top), src: DEV_UP });
    yt.forEach((sec, i) => secs.push({
      title: sec.title, strap: sec.strap, avatar: sec.avatar,
      style: sec.rows ? "rows" : (i === 0 && sec.items.length >= 6 && !DESKTOP && MODE !== "sc" ? "grid" : "cards"),
      items: sec.items.map((x) => (x.kind === "song" ? known(x) : x)), src: SRC,
    }));
    if (recent.length) secs.push({ title: "Son dinlenenler", strap: "bu " + DEV + "da", style: "cards", items: mine(recent), src: DEV_UP });
    if (forgotten.length) secs.push({ title: "Unutulan favoriler", strap: "bir süredir çalmadın", style: "cards", items: mine(forgotten), src: DEV_UP });
    if (pls.length) secs.push({
      title: "Listelerin", style: "cards", src: DEV_UP,
      items: pls.map((p) => ({ kind: "pl", id: p.id, title: p.name, artist: p.count + " şarkı" + (p.yt ? (p.sc ? " · SC" : " · YT") : ""), coverV: p.coverV })),
    });
    if (yt.length && top.length) secs.push({ title: "Çok dinlediklerin", style: DESKTOP ? "cards" : "grid", items: mine(top), src: DEV_UP });
    if (fresh.length) secs.push({ title: "Yeni eklenenler", style: "cards", items: mine(fresh), src: DEV_UP });

    // Masaüstü YT: hesabın ana sayfası geldiyse sadece o (music.youtube.com'daki gibi), kendi bölümlerimizi katma.
    if (MODE === "yt" && yt.length) secs.splice(0, secs.length, ...secs.filter((x) => x.src === "YT"));
    document.documentElement.classList.toggle("ytm-home", !!(MODE === "yt" && moods.length));

    // Yeniden çizerken kaydırma yerleri kaybolmasın.
    const keep = {};
    $$(".hscroll", el).forEach((h) => { keep[h.dataset.sec] = h.scrollLeft; });

    homeItems = [];
    if (!secs.length) {
      setHtml(el, '<div class="panel home-empty"><div class="panel-head"><h2>HOŞ GELDİN</h2></div>' +
        '<p class="panel-desc">Henüz dinlediğin bir şey yok. YouTube Music hesabınla giriş yaparsan sana özel ana sayfa ve listelerin gelir; ' +
        "ya da ARA'dan şarkı bul, " + DEV + "daki müzikleri tara.</p>" +
        '<div class="row-btns"><button class="btn btn-solid" type="button" id="he-login">◉ GİRİŞ YAP</button>' +
        '<button class="btn" type="button" data-go="search">⌕ ARA</button>' +
        '<button class="btn btn-ghost" type="button" id="he-scan">◆ ' + (DESKTOP ? "MÜZİK KLASÖRÜ SEÇ" : "TELEFONU TARA") + "</button></div></div>");
      const lg = $("#he-login");
      if (acct.loggedIn) lg.remove(); else lg.addEventListener("click", () => $("#acct-login").click());
      $("#he-scan").addEventListener("click", () => (DESKTOP ? $("#local-pick") : $("#scan")).click());
      return;
    }
    const cur = S.cur && S.cur.id;
    const moodRow = MODE === "yt" && moods.length && S.online ? '<div class="ytm-chips">' + moods.map((c) =>
      '<button type="button" data-mood="' + esc(c.params) + '"' + (homeChip && homeChip.params === c.params ? ' aria-pressed="true"' : "") + ">" + esc(c.title) + "</button>").join("") + "</div>" : "";
    setHtml(el, moodRow + secs.map((sec, si) => {
      const key = sec.src + ":" + sec.title;
      const cells = sec.items.map((it) => {
        const h = homeItems.push(it) - 1;
        const nope = it.kind === "song" && !S.online && !it.dl ? " is-nope" : "";
        const isCur = it.kind === "song" && it.id === cur ? " is-cur" : "";
        if (sec.style === "rows") return songRow(it, h, { remote: !it.known }).replace('data-k="', 'data-h="');
        if (sec.style === "grid") {
          return '<button type="button" class="tile' + nope + isCur + '" data-h="' + h + '">' + itemArt(it) +
            '<span class="lbl">' + esc(it.title) + "</span></button>";
        }
        return '<button type="button" class="card' + (it.kind !== "song" ? " is-list" : "") + (it.kind === "artist" ? " is-artist" : "") + nope + isCur + '" data-h="' + h + '">' + itemArt(it) +
          '<div class="nm">' + esc(it.title) + '</div><div class="ar">' + esc(it.sub || it.artist || "") + "</div></button>";
      }).join("");
      return '<section class="hs"><div class="hs-head">' + (sec.avatar ? '<img class="hs-av" src="' + esc(sec.avatar) + '" alt="">' : "") +
        '<div class="tt">' + (sec.strap ? '<div class="st">' + esc(sec.strap) + "</div>" : "") +
        "<h2>" + esc(sec.title) + "</h2></div>" +
        (DESKTOP && sec.style !== "rows" ? '<div class="hs-nav"><button type="button" class="hs-more">Diğer</button>' +
          '<button type="button" class="hs-arrow" data-dir="-1">‹</button><button type="button" class="hs-arrow" data-dir="1">›</button></div>' : "") +
        (sec.items.every((x) => x.kind === "song") ? '<button type="button" class="hs-all" data-playall="1">HEPSİNİ ÇAL</button>' : "") +
        '<span class="src">' + sec.src + "</span></div>" +
        '<div class="hscroll hs-' + sec.style + '" data-sec="' + esc(key) + '">' + cells + "</div></section>";
    }).join(""));
    $$(".hscroll", el).forEach((h) => { if (keep[h.dataset.sec]) h.scrollLeft = keep[h.dataset.sec]; });
  }
  bindSongList($("#home"), () => homeItems, () => ({ kind: "home" }), "[data-h]", "h");

  $("#chips").addEventListener("click", (e) => {
    const b = e.target.closest("[data-chip]");
    if (!b) return;
    const c = b.dataset.chip;
    if (c === "shuffle") {
      const pool = S.online ? lib : lib.filter((x) => x.dl);
      if (pool.length) enqueue(pool, "shuffle"); else toast("kitaplık boş — ARA'dan şarkı ekle");
    } else if (c === "dl") {
      libMode = "dl"; libLimit = LIB_LIMIT; go("lib");
    } else if (c === "liked") {
      const lm = J(FM.playlists(), []).find((p) => p.src === "yt:LM");
      if (lm) { openPlaylist(lm.id); return; }
      const liked = lib.filter((x) => x.liked);
      if (liked.length) openSheet({ kind: "virt", name: "Beğenilenler", songs: liked }); else toast("beğenilen yok");
    } else if (c === "local") {
      const loc = lib.filter((x) => x.local);
      if (loc.length) enqueue(loc, "shuffle"); else toast("yerel şarkı yok");
    } else if (c === "refresh") {
      if (!S.online) { toast("internet yok", true); return; }
      loadHome(true);
      renderHome();
    }
  });

  // --- KİTAPLIK ------------------------------------------------------------------------------------

  const LIB_MODES = [["lists", "LİSTELER"], ["dl", "İNDİRİLENLER"]];
  const dlOpen = new Set();
  let libMode = "lists";
  let libShown = [];
  let lists = [];
  const LIB_LIMIT = 400;
  let libLimit = LIB_LIMIT;

  function libFiltered() {
    const q = norm($("#lib-q").value.trim());
    let arr = lib;
    if (libMode === "dl") arr = arr.filter((s) => s.dl);
    else if (libMode === "liked") arr = arr.filter((s) => s.liked);
    if (q) arr = arr.filter((s) => norm(s.title + " " + s.artist).includes(q));
    return arr;
  }

  /** İndirilenler: her liste ayrı grup (hangi listeden indirildiği), en altta tümü. */
  function renderDlGroups(el) {
    const pls = J(FM.playlists(), []);
    const all = lib.filter((s) => s.dl);
    const byId = new Map(all.map((s) => [s.id, s]));
    const groups = pls.map((p) => ({ key: p.id, p, songs: (p.ids || []).map((id) => byId.get(id)).filter(Boolean) }))
      .filter((g) => g.songs.length);
    groups.push({ key: "__all", all: true, songs: all });
    $("#lib-sec").innerHTML = "<b>↓</b> " + all.length + " şarkı · " + (groups.length - 1) + " liste";
    if (!all.length) { setHtml(el, '<div class="empty-box">indirilen yok</div>'); libShown = []; return; }
    libShown = [];
    libGroups = groups;
    setHtml(el, groups.map((g, gi) => {
      const open = dlOpen.has(g.key);
      const start = libShown.length;
      if (open) libShown.push(...g.songs);
      const head = '<button type="button" class="dl-head" data-g="' + gi + '">' +
        (g.all ? '<div class="art"></div>' : coverHtml(g.p)) +
        '<div class="t"><div class="nm">' + (g.all ? "TÜM İNDİRİLENLER" : esc(g.p.name)) + '</div><div class="ar">' +
        (g.all ? g.songs.length + " şarkı" : "<b>" + g.songs.length + "</b> / " + g.p.count + " indirili") + "</div></div>" +
        '<span class="pl" data-gplay="' + gi + '">▶</span><span class="chev">›</span></button>';
      const rows = open ? '<div class="dl-songs">' + g.songs.map((s, i) => songRow(s, start + i)).join("") + "</div>" : "";
      return '<div class="dl-group' + (open ? " is-open" : "") + (g.all ? " is-all" : "") + '">' + head + rows + "</div>";
    }).join(""));
  }
  let libGroups = [];

  function renderLib() {
    const scLibOn = HAS_SC && MODE === "sc";
    $('[data-view="lib"] .page').classList.toggle("is-sclib", scLibOn);
    $("#sclib").hidden = !scLibOn;
    if (scLibOn) { renderScLib(); return; }
    renderLibChips();
    $("#lib-mode-name").textContent = (LIB_MODES.find((m) => m[0] === libMode) || LIB_MODES[0])[1];
    const isLists = libMode === "lists";
    $("#lib-bar").hidden = isLists || (libMode === "dl" && !$("#lib-q").value.trim());
    $("#lib-q").placeholder = isLists ? "listelerde ara" : "şarkı ara (internetsiz çalışır)";
    const el = $("#lib-list");

    if (isLists) {
      lists = J(FM.playlists(), []);
      const q = norm($("#lib-q").value.trim());
      const shown = q ? lists.filter((p) => norm(p.name).includes(q)) : lists;
      $("#lib-sec").innerHTML = "<b>≡</b> " + lists.length + " liste";
      if (!shown.length) {
        setHtml(el, '<div class="empty-box">' + (lists.length ? "eşleşen liste yok" : "liste yok") + "</div>");
        return;
      }
      const dlTxt = (p) => (p.dl === p.count && p.count ? '<span class="dl">↓ hepsi indirili</span>' : p.dl + " indirili");
      const row = (p) =>
        '<div class="row pl-row" data-pl="' + esc(p.id) + '">' +
        coverHtml(p) +
        '<div class="t"><div class="nm">' + esc(p.name) + '</div><div class="ar">' + (p.yt ? '<span class="yt-tag">' + (p.sc ? "SC" : "YT") + "</span> · " : "") + p.count + " şarkı · " +
        dlTxt(p) + "</div></div>" +
        '<button class="more" type="button" data-act="plmore">⋯</button></div>';
      const card = (p) =>
        '<div class="pl-card" data-pl="' + esc(p.id) + '">' + coverHtml(p) +
        '<button class="more" type="button" data-act="plmore">⋯</button>' +
        '<div class="nm">' + esc(p.name) + '</div><div class="ar">' + srcTag(p) + " " + p.count + " şarkı · " + dlTxt(p) + "</div></div>";
      if (!DESKTOP) { setHtml(el, shown.map(row).join("")); return; }
      // Masaüstü: önce YouTube (ve kendi listelerin), çizgi, sonra SoundCloud; liste ya da kart görünümü.
      const draw = libView === "grid" ? card : row;
      const wrap = (arr) => '<div class="' + (libView === "grid" ? "pl-grid" : "pl-rows") + '">' + arr.map(draw).join("") + "</div>";
      const [yt, scl] = splitLists(shown);
      setHtml(el, (yt.length ? '<div class="lib-grp mono">YOUTUBE MUSIC · ' + yt.length + "</div>" + wrap(yt) : "") +
        (scl.length ? '<div class="lib-grp mono is-sc">SOUNDCLOUD · ' + scl.length + "</div>" + wrap(scl) : ""));
      return;
    }

    if (libMode === "dl" && !$("#lib-q").value.trim()) { renderDlGroups(el); return; }
    libShown = libFiltered();
    const dl = lib.filter((s) => s.dl).length;
    $("#lib-sec").innerHTML = "<b>♪</b> " + libShown.length + " şarkı" + (libMode === "all" ? " · " + dl + " internetsiz çalar" : "");
    if (!libShown.length) {
      const msg = $("#lib-q").value ? "eşleşen şarkı yok" : {
        dl: "indirilen yok",
        all: "kitaplık boş",
        liked: "beğenilen yok",
      }[libMode];
      setHtml(el, '<div class="empty-box">' + msg + "</div>");
      return;
    }
    const part = libShown.slice(0, libLimit);
    setHtml(el, part.map((s, k) => songRow(s, k)).join("") +
      (libShown.length > part.length ? '<button class="btn btn-ghost" style="margin:1rem auto" type="button" id="lib-more">+ ' + (libShown.length - part.length) + " DAHA</button>" : ""));
  }

  // Masaüstü: liste / kart görünümü ve boyut (sağ üst), tarayıcıda hatırlanır.
  let libView = "list";
  if (DESKTOP) {
    try { libView = localStorage.getItem("fm.libView") || "list"; } catch (e) {}
    let size = 1;
    try { size = Number(localStorage.getItem("fm.libSize")) || 1; } catch (e) {}
    const applyView = () => {
      $("#lib-list").style.setProperty("--lsz", String(size));
      $("#lib-size").value = size;
      $("#lib-size").style.setProperty("--p", (((size - 0.7) / 1.1) * 100).toFixed(1) + "%");
      $$("#lib-view [data-v]").forEach((b) => b.setAttribute("aria-pressed", String(b.dataset.v === libView)));
    };
    applyView();
    $("#lib-size").addEventListener("input", (e) => {
      size = Number(e.target.value) || 1;
      try { localStorage.setItem("fm.libSize", String(size)); } catch (er) {}
      applyView();
    });
    $("#lib-view").addEventListener("click", (e) => {
      const b = e.target.closest("[data-v]");
      if (!b) return;
      libView = b.dataset.v;
      try { localStorage.setItem("fm.libView", libView); } catch (er) {}
      applyView();
      if (libMode === "lists") renderLib();
    });
  }

  // Görünüm düğmesi: dokun → sonraki (LİSTELER → İNDİRİLENLER → BEĞENİLENLER → TÜM ŞARKILAR).
  $("#lib-mode").addEventListener("click", () => {
    const i = LIB_MODES.findIndex((m) => m[0] === libMode);
    libMode = LIB_MODES[(i + 1) % LIB_MODES.length][0];
    libLimit = LIB_LIMIT;
    $("#lib-list").scrollTop = 0;
    replay($("#lib-list"), "a-sw");
    renderLib();
  });
  function renderLibChips() {
    setHtml($("#lib-chips"), [["lists", "LİSTELER"], ["all", "ŞARKILAR"], ["dl", "İNDİRİLENLER"], ["liked", "BEĞENİLENLER"]].map(([k, t]) =>
      '<button type="button" data-m="' + k + '" aria-pressed="' + (libMode === k) + '">' + t + "</button>").join(""));
  }
  $("#lib-chips").addEventListener("click", (e) => {
    const b = e.target.closest("[data-m]");
    if (!b || b.dataset.m === libMode) return;
    libMode = b.dataset.m;
    libLimit = LIB_LIMIT;
    $('[data-view="lib"] .page').scrollTop = 0;
    replay($("#lib-list"), "a-sw");
    renderLib();
  });
  $("#lib-find").addEventListener("click", () => {
    const box = $("#lib-search");
    box.hidden = !box.hidden;
    $("#lib-find").setAttribute("aria-pressed", String(!box.hidden));
    if (box.hidden) { $("#lib-q").value = ""; renderLib(); } else $("#lib-q").focus();
  });
  $("#lib-new").addEventListener("click", () => menu({
    title: "EKLE",
    items: [
      { g: "≡", t: "Yeni liste", fn: () => ask("YENİ LİSTE", "", (name) => { FM.createPlaylist(name, "[]"); toast("≡ oluşturuldu: " + name); libMode = "lists"; renderLib(); }) },
      { g: "⇣", t: "YouTube linkinden al", fn: () => ask("YOUTUBE / YT MUSIC LİNKİ", "", (url) => importLink(url), { placeholder: "https://music.youtube.com/playlist?list=…", ok: "AL" }) },
      acct.loggedIn && { g: "↻", t: "YouTube kitaplığını eşitle", fn: syncAccount },
      sc.loggedIn && { g: "↻", t: "SoundCloud kitaplığını eşitle", fn: scSync },
      { g: "◆", t: DESKTOP ? "Müzik klasörü seç" : "Telefondaki müzikleri tara", fn: () => (DESKTOP ? $("#local-pick") : $("#scan")).click() },
    ],
  }));
  $("#lib-q").addEventListener("input", () => { libLimit = LIB_LIMIT; renderLib(); });
  $("#lib-q-x").addEventListener("click", (e) => { e.preventDefault(); $("#lib-find").click(); });
  bindSongList($("#lib-list"), () => libShown, () => ({ kind: "lib" }));
  $("#lib-list").addEventListener("click", (e) => {
    if (e.target.closest("#lib-more")) { libLimit += LIB_LIMIT; renderLib(); return; }
    const gp = e.target.closest("[data-gplay]");
    if (gp) { const g = libGroups[Number(gp.dataset.gplay)]; if (g) enqueue(g.songs, "replace"); return; }
    const gh = e.target.closest("[data-g]");
    if (gh) {
      const g = libGroups[Number(gh.dataset.g)];
      if (!g) return;
      if (dlOpen.has(g.key)) dlOpen.delete(g.key); else dlOpen.add(g.key);
      renderLib();
      return;
    }
    const pl = e.target.closest("[data-pl]");
    if (!pl) return;
    if (e.target.closest("[data-act=plmore]")) { openListMenu(pl.dataset.pl); return; }
    openPlaylist(pl.dataset.pl);
  });
  $("#lib-play").addEventListener("click", () => { if (libShown.length) enqueue(libShown, "replace"); else toast("liste boş"); });
  $("#lib-shuf").addEventListener("click", () => { if (libShown.length) enqueue(libShown, "shuffle"); else toast("liste boş"); });
  $("#lib-add").addEventListener("click", () => { if (libShown.length) enqueue(libShown, "end"); else toast("liste boş"); });
  // --- liste ayrıntısı (sheet) ---------------------------------------------------------------------

  /** sh = { kind: "pl" | "yt", id?, url?, name, songs } */
  let sh = null;

  /** Açık sayfanın altındakiler: albümden geri dönünce sanatçı sayfasına dön. */
  const shStack = [];
  const fwdStack = [];
  function openSheet(data, fromFwd) {
    if (!fromFwd) fwdStack.length = 0;
    const open = !$("#sheet").hidden && !$("#sheet").classList.contains("a-out");
    if (open && sh) { sh._scroll = $("#sheet-body").scrollTop; shStack.push(sh); } else shStack.length = 0;
    sh = data;
    if (!open) showOver($("#sheet")); else replay($("#sheet-body"), "a-sw");
    $("#sheet-body").scrollTop = 0;
    renderSheet();
  }
  /** Geri: önceki sayfa varsa ona dön, yoksa kapat. */
  function closeSheet() {
    spinner($("#sheet-spin"), false);
    if (shStack.length) {
      if (sh) fwdStack.push(sh);
      sh = shStack.pop();
      replay($("#sheet-body"), "a-sw");
      renderSheet();
      $("#sheet-body").scrollTop = sh._scroll || 0;
      return;
    }
    if (sh) fwdStack.push(sh);
    hideOver($("#sheet"));
    sh = null;
  }
  /** Alt menü vb.: tüm sayfa geçmişiyle birlikte kapat. */
  function closeSheetAll() {
    shStack.length = 0;
    if (!$("#sheet").hidden) { hideOver($("#sheet")); sh = null; spinner($("#sheet-spin"), false); }
  }
  function renderSheet() {
    if (!sh) return;
    $("#sheet-title").textContent = sh.kind === "artist" ? "SANATÇI" : "LİSTE";
    // SoundCloud profili ve YT raflı sanatçı sayfası (masaüstünde geniş, telefonda YT Music gibi).
    const desk = sh.kind === "artist" && !sh.loading;
    $("#sheet").classList.toggle("is-artist-desk", !!(desk && ((DESKTOP && sh.shelves) || sh.sca)));
    $("#sheet").classList.toggle("is-sc-artist", !!(desk && sh.sca));
    $("#sheet").classList.toggle("is-artist-yt", !!(desk && !DESKTOP && sh.shelves && !sh.sca));
    $("#sheet").classList.toggle("is-y2", y2() && !desk);
    if (!(desk && !DESKTOP && sh.shelves && !sh.sca)) {
      const past = y2() && !desk && $("#sheet-hero").offsetHeight > 70 && $("#sheet-body").scrollTop > $("#sheet-hero").offsetHeight - 70;
      $("#sheet").classList.toggle("is-scrolled", past);
      if (past) $("#sheet-title").textContent = sh.name || "";
    }
    if (desk && sh.sca) { renderScArtistDesk(); return; }
    if (desk && sh.shelves) { if (DESKTOP) renderArtistDesk(); else renderArtistMobile(); return; }
    $("#sheet-hero").className = "sheet-hero";
    const songs = sh.songs || [];
    const hero = $("#sheet-hero");
    if (sh.loading && !sh.name) hero.innerHTML = "";
    else {
      const img = sh.kind === "pl" ? coverHtml(sh)
        : '<div class="art">' + (sh.thumb ? '<img src="' + esc(sh.thumb) + '" onerror="this.remove()" alt="">' : "") + "</div>";
      const sub = sh.kind === "artist" ? "sanatçı" : sh.kind === "pl" ? (sh.yt ? (sh.sc ? "SoundCloud" : "YouTube") : "liste") : sh.kind === "virt" ? "beğenilenler" : "YouTube";
      const btns = (sh.kind === "pl" ? '<button class="btn btn-ghost" type="button" data-hero="cover">▣ KAPAK</button>' : "") +
        (sh.kind === "artist" && sh.allId ? '<button class="btn btn-ghost" type="button" data-hero="all">TÜM ŞARKILAR →</button>' : "");
      hero.innerHTML = img + '<div class="t"><div class="nm">' + esc(sh.name || "") + '</div><div class="ar">' + sub + "</div>" + btns + "</div>";
    }
    const dl = songs.filter((s) => s.dl).length;
    $("#sheet-sec").innerHTML = sh.loading ? "" : "<b>♪</b> " + songs.length + " şarkı · " + dl + " indirili" + (sh.kind === "yt" ? " · YouTube'dan" : "");
    $("#sheet-bar").hidden = !!sh.loading;
    const el = $("#sheet-list");
    if (sh.loading) { setHtml(el, ""); return; }
    if (!songs.length) {
      if (!(sh.lists || []).length) {
        setHtml(el, '<div class="empty-box">' + (sh.kind === "pl" ? "liste boş" : "şarkı bulunamadı") + "</div>");
        return;
      }
    }
    const ls = sh.lists || [];
    const up = (t, d) => esc((t || d).toLocaleUpperCase("tr"));
    setHtml(el, (sh.kind === "artist" && songs.length ? '<div class="sec" style="padding:.4rem 0 .3rem"><b>♪</b> ' + up(sh.songsTitle, "Popüler şarkılar") + "</div>" : "") +
      songs.map((s, k) => songRow(s, k, { handle: sh.kind === "pl", remote: sh.kind !== "pl" && !s.dl })).join("") +
      (ls.length ? '<div class="sec" style="padding:1.2rem 0 .3rem"><b>≡</b> ' + up(sh.listsTitle, "Albümler · Tekliler") + "</div>" + ls.map((r, i) =>
        '<div class="row pl-row" data-k="' + (songs.length + i) + '">' + artHtml(r, true) +
        '<div class="t"><div class="nm">' + esc(r.title) + '</div><div class="ar">' + esc(r.artist || "") + "</div></div>" +
        '<span class="more">→</span></div>').join("") : "") +
      (sh.kind === "pl" && S.online ? '<div class="sugg-head"><div class="sec"><b>≈</b> ÖNERİLEN</div><button class="btn btn-ghost" type="button" data-sugg="more">↻</button></div>' +
        '<div class="sugg">' + (sh.sugg || []).map((s, i) => songRow(s, songs.length + ls.length + i, { remote: !s.dl })).join("") +
        (sh.sugg && !sh.sugg.length ? '<div class="empty-box">öneri yok</div>' : "") + "</div>" : ""));
    if (sh.kind === "pl" && S.online && !sh.sugg && !sh.suggBusy) loadPlSugg();
  }
  /** Listenin şarkılarından rastgele birkaçına benzer şarkılar. */
  function loadPlSugg() {
    const cur = sh;
    if (!cur) return;
    cur.suggBusy = true;
    const pool = cur.songs.slice();
    for (let i = pool.length - 1; i > 0; i--) { const j = (Math.random() * (i + 1)) | 0; [pool[i], pool[j]] = [pool[j], pool[i]]; }
    suggest(pool, cur.songs.map((s) => s.id).concat((cur.sugg || []).map((s) => s.id)), 20, cur.songs.concat(cur.sugg || [])).then((items) => {
      cur.sugg = items;
      if (sh === cur) renderSheet();
    }).finally(() => { cur.suggBusy = false; });
  }
  $("#sheet-list").addEventListener("click", (e) => {
    if (!e.target.closest("[data-sugg]") || !sh) return;
    if (!S.online) { toast("internet yok", true); return; }
    sh.sugg = null;
    renderSheet();
  });
  function openPlaylist(id) {
    const p = J(FM.playlist(id), null);
    if (!p) { toast("liste bulunamadı", true); return; }
    openSheet({ kind: "pl", id: p.id, name: p.name, songs: p.songs, coverV: p.coverV, yt: p.yt, sc: p.sc });
  }
  function reloadSheet() {
    if (sh && sh.kind === "pl") {
      const p = J(FM.playlist(sh.id), null);
      if (!p) { closeSheetAll(); return; }
      sh.name = p.name; sh.songs = p.songs; sh.coverV = p.coverV;
      renderSheet();
    } else if (sh && sh.kind !== "pl" && sh.songs) {
      // İndirme durumu değişmiş olabilir.
      const byId = new Map(lib.map((s) => [s.id, s]));
      sh.songs = sh.songs.map((s) => byId.get(s.id) || s);
      renderSheet();
    }
  }
  /** YouTube listesi / albüm / karışık: kimlik (PL…, OLAK…, RD…) ya da adres. */
  function openArtist(id, name, thumb) {
    if (!S.online) { toast("internet yok", true); return; }
    const ref = "artist:" + id;
    openSheet({ kind: "artist", url: ref, name: name || "", thumb: thumb || "", loading: true, songs: [], lists: [] });
    spinner($("#sheet-spin"), true);
    call("artist", id).then((d) => {
      if (!sh || sh.url !== ref) return;
      spinner($("#sheet-spin"), false);
      Object.assign(sh, { loading: false, name: d.name || name, thumb: d.thumb || thumb, songs: d.songs || [], lists: d.lists || [], allId: d.all || null, songsTitle: d.songsTitle || "", listsTitle: d.listsTitle || "" });
      // Masaüstü (YouTube): raflar; tıklanabilir öğeler sh.lists'te (şarkılardan sonra) sırayla durur.
      // Masaüstü (SoundCloud): profil sayfası; tıklanabilir öğeleri çizim sırasında sh.lists'e dizer.
      if (HAS_SC && d.sc) Object.assign(sh, { sca: d.sc, scaTab: "all", songs: [], lists: [] });
      else if (d.shelves && d.shelves.length) {
        Object.assign(sh, { shelves: d.shelves, banner: d.banner || "", monthly: d.monthly || "", subs: d.subs || "", radio: d.radio || "", shuffle: d.shuffle || "" });
        sh.lists = [].concat(...d.shelves.map((x) => x.items));
      }
      renderSheet();
    }).catch((e) => {
      spinner($("#sheet-spin"), false);
      if (sh && sh.url === ref) { sh.loading = false; renderSheet(); }
      toast("sanatçı açılamadı: " + e.message, true);
    });
  }

  function openYtList(ref, name, thumb) {
    if (!S.online) { toast("internet yok", true); return; }
    const m = /[?&]list=([\w-]+)/.exec(ref || "");
    const id = m ? m[1] : (/^[\w-]+$/.test(ref || "") ? ref : null);
    openSheet({ kind: "yt", url: ref, name: name || "LİSTE", thumb: thumb || "", loading: true, songs: [] });
    spinner($("#sheet-spin"), true);
    (id ? call("openYt", id) : call("openList", ref)).then((d) => {
      if (!sh || sh.url !== ref) return;
      spinner($("#sheet-spin"), false);
      sh.loading = false; sh.name = name || d.name; sh.songs = d.songs || [];
      renderSheet();
    }).catch((e) => {
      spinner($("#sheet-spin"), false);
      if (sh && sh.url === ref) { sh.loading = false; renderSheet(); }
      toast("liste açılamadı: " + e.message, true);
    });
  }
  function importLink(url) {
    url = (url || "").trim();
    if (!url) return;
    if (!S.online) { toast("internet yok", true); return; }
    openSheet({ kind: "yt", url, name: "YÜKLENİYOR", loading: true, songs: [] });
    spinner($("#sheet-spin"), true);
    call("importLink", url).then((d) => {
      spinner($("#sheet-spin"), false);
      if (!sh || sh.url !== url) return;
      sh.loading = false; sh.name = d.name; sh.songs = d.songs || [];
      renderSheet();
    }).catch((e) => {
      spinner($("#sheet-spin"), false);
      closeSheet();
      toast("link açılamadı: " + e.message, true);
    });
  }

  $("#sheet-back").addEventListener("click", closeSheet);
  bindSongList($("#sheet-list"), () => (sh ? sh.songs.concat(sh.lists || [], sh.sugg || []) : []), () => (sh ? {
    kind: sh.kind, pid: sh.id, list: sh.songs,
    onAdd: (it) => {
      // Öneriden ＋ → bu listeye ekle; listedeki şarkıda ＋ → sıraya.
      if (sh.kind === "pl" && sh.sugg && sh.sugg.includes(it)) {
        FM.addToPlaylist(sh.id, JSON.stringify([it]));
        sh.sugg = sh.sugg.filter((x) => x !== it);
        toast("≡ listeye eklendi");
        reloadSheet();
      } else enqueue([it], "end");
    },
  } : {}), ".row, .card, .scs-tr, .scl-card, .sca-rel, .sca-fans .art");
  $("#sheet-hero").addEventListener("click", (e) => {
    const b = e.target.closest("[data-hero]");
    if (!b || !sh) return;
    if (b.dataset.hero === "cover") coverMenu(sh.id);
    if (b.dataset.hero === "all") openYtList(sh.allId, sh.name + " · tüm şarkılar");
    if (b.dataset.hero === "shuffle" || b.dataset.hero === "radio") {
      const pl = b.dataset.hero === "shuffle" ? sh.shuffle : sh.radio;
      if (!pl) { if (sh.songs.length) enqueue(sh.songs, "shuffle"); return; }
      toast(b.dataset.hero === "shuffle" ? "⤮ karıştırılıyor…" : "◉ mix hazırlanıyor…");
      call("openYt", pl).then((d) => { if (d.songs && d.songs.length) enqueue(d.songs, b.dataset.hero === "shuffle" ? "shuffle" : "replace"); })
        .catch((er) => toast("açılamadı: " + er.message, true));
    }
  });
  $("#sheet-list").addEventListener("click", (e) => {
    if (e.target.closest("[data-hero-all]") && sh && sh.allId) { e.stopPropagation(); openYtList(sh.allId, sh.name + " · tüm şarkılar"); }
    if (e.target.closest('[data-arm="playall"]') && sh && sh.songs && sh.songs.length) { e.stopPropagation(); enqueue(sh.songs, "replace", 0); }
  }, true);
  makeDraggable($("#sheet-list"), (from, to) => {
    if (!sh || sh.kind !== "pl") return;
    FM.plMove(sh.id, from, to);
    sh.songs.splice(to, 0, sh.songs.splice(from, 1)[0]);
    renderSheet();
  });
  $("#sh-play").addEventListener("click", () => sh && enqueue(sh.songs, "replace"));
  $("#sh-shuf").addEventListener("click", () => sh && enqueue(sh.songs, "shuffle"));
  $("#sh-add").addEventListener("click", () => sh && enqueue(sh.songs, "end"));
  $("#sh-dl").addEventListener("click", () => {
    if (!sh) return;
    const n = FM.download(JSON.stringify(sh.songs.filter((s) => !s.dl)));
    toast(n ? "↓ " + n + " şarkı indiriliyor" : "hepsi zaten indirili");
  });
  $("#sheet-more").addEventListener("click", () => {
    if (!sh) return;
    if (sh.kind === "pl") { openListMenu(sh.id); return; }
    menu({
      title: sh.name,
      items: [
        { g: "≡", t: "Liste olarak kaydet", fn: () => saveYtList() },
        { g: "↓", t: "Kaydet ve hepsini indir", fn: () => saveYtList(true) },
      ],
    });
  });
  function saveYtList(download) {
    if (!sh || !sh.songs.length) return;
    const id = FM.createPlaylist(sh.name || "liste", JSON.stringify(sh.songs));
    if (download) FM.download(JSON.stringify(sh.songs));
    toast("≡ kaydedildi" + (download ? " · indiriliyor" : ""));
    openPlaylist(id);
  }

  function coverMenu(pid) {
    const p = J(FM.playlist(pid), null);
    if (!p) return;
    menu({
      title: "KAPAK", sub: p.name,
      items: [
        { g: "▣", t: "Galeriden resim seç", fn: () => { FM.pickCover(pid); toast("resim seç"); } },
        p.custom && { g: "✕", t: "Kendi kapağımı kaldır", fn: () => { FM.removeCover(pid); toast("kapak kaldırıldı"); } },
      ],
    });
  }

  function openListMenu(pid, extra) {
    const p = J(FM.playlist(pid), null);
    if (!p) return;
    menu({
      title: p.name,
      sub: p.songs.length + " şarkı",
      items: [
        { g: "▶", t: "Çal", fn: () => enqueue(p.songs, "replace") },
        { g: "⤮", t: "Karışık çal", fn: () => enqueue(p.songs, "shuffle") },
        { g: "↳", t: "Sıradaki olarak ekle", fn: () => enqueue(p.songs, "next") },
        { g: "＋", t: "Sıranın sonuna ekle", fn: () => enqueue(p.songs, "end") },
        { g: "↓", t: "Hepsini indir", fn: () => { const n = FM.download(JSON.stringify(p.songs)); toast(n ? "↓ " + n + " şarkı indiriliyor" : "hepsi zaten indirili"); } },
        p.yt && { g: "↻", t: (p.sc ? "SoundCloud" : "YouTube") + "'dan tazele", fn: () => {
          if (!S.online) { toast("internet yok", true); return; }
          toast("↻ tazeleniyor…");
          call("syncList", pid).then((d) => { toast("↻ " + d.songs + " şarkı"); reloadSheet(); }).catch((e) => toast(e.message, true));
        } },
        { g: "▣", t: "Kapak resmi", fn: () => coverMenu(pid) },
        { g: "✎", t: "Yeniden adlandır", fn: () => ask("LİSTEYİ YENİDEN ADLANDIR", p.name, (name) => { FM.plRename(pid, name); reloadSheet(); renderLib(); }) },
        { g: "✕", t: "Listeyi sil", danger: true, fn: () => confirmDo("“" + p.name + "” silinsin mi? Şarkılar kitaplıkta kalır.", () => { FM.plDelete(pid); if (sh && sh.id === pid) closeSheetAll(); renderLib(); toast("liste silindi"); }) },
        ...(extra || []),
      ],
    });
  }

  // --- ARA ---------------------------------------------------------------------------------------

  let sFilter = DESKTOP ? "all" : "songs";
  let sResults = [];
  let sAll = null; // masaüstü "TÜMÜ" araması: {top, items} (YT) ya da {users, items} (SC)
  let sLastQ = "";

  function renderSearchState() {
    $("#s-offline").hidden = !!S.online;
  }
  function subs(n) {
    if (n >= 1e6) return (n / 1e6).toFixed(n >= 1e7 ? 0 : 1).replace(".", ",") + " Mn";
    if (n >= 1e3) return Math.round(n / 1e3) + " B";
    return String(n);
  }
  function renderSearch() {
    const el = $("#s-list");
    if ((DESKTOP && sAll) || (MODE === "sc" && (sAll || sResults.length))) { renderSearchDesk(el); return; }
    $("#s-sec").innerHTML = sLastQ ? "<b>&gt;</b> “" + esc(sLastQ) + "” · " + sResults.length + " sonuç" : "";
    if (!sResults.length) { setHtml(el, sLastQ ? '<div class="empty-box">sonuç yok</div>' : ""); return; }
    const byId = new Map(lib.map((s) => [s.id, s]));
    setHtml(el, sResults.map((r, k) => {
      if (r.kind === "artist") {
        return '<div class="row pl-row" data-k="' + k + '">' + artHtml(r, true) +
          '<div class="t"><div class="nm">' + esc(r.title) + '</div><div class="ar">sanatçı' + (r.subs > 0 ? " · " + subs(r.subs) + " abone" : "") + "</div></div>" +
          '<span class="more">→</span></div>';
      }
      if (r.kind === "list") {
        return '<div class="row pl-row" data-k="' + k + '">' + artHtml(r, true) +
          '<div class="t"><div class="nm">' + esc(r.title) + '</div><div class="ar">' + esc(r.artist || "") + (r.count > 0 ? " · " + r.count + " şarkı" : "") + "</div></div>" +
          '<span class="more">→</span></div>';
      }
      const known = byId.get(r.id);
      return songRow(known ? Object.assign({}, r, { dl: known.dl, liked: known.liked }) : r, k, { remote: true });
    }).join(""));
  }
  function doSearch(auto) {
    const q = $("#s-q").value.trim();
    if (!q) return;
    if (auto && q === sLastQ && sFilter === sLastF) return;
    if (!auto) $("#s-q").blur();
    if (/^(https?:\/\/)?([\w-]+\.)?(youtube\.com|youtu\.be)\//i.test(q)) { importLink(q); return; }
    if (DESKTOP) {
      // Liste / sanatçı / çalar / ayarlar açıkken aranınca onları kapatıp sonuçlara geç.
      closePlayer(true); closeSettings(); closeSheetAll();
      if (tab !== "search") go("search");
    }
    if (!S.online) { renderSearchState(); toast("internet yok", true); return; }
    sLastQ = q;
    const f = sFilter;
    sLastF = f;
    sResults = [];
    sAll = null;
    renderSearch();
    $("#s-sec").innerHTML = "";
    spinner($("#s-spin"), true);
    const mode = MODE;
    const all = f === "all" && (DESKTOP || mode === "sc");
    (all ? call("searchAll", q, mode) : call("search", q, f, mode)).then((arr) => {
      if (q !== sLastQ || f !== sFilter || mode !== MODE) return;
      if (all) {
        sAll = arr || {};
        // Tıklanabilir öğeler tek dizide: (YT) üst sonuç + onun şarkıları + diğerleri, (SC) kişiler + parçalar/listeler.
        sResults = mode === "sc" ? (sAll.users || []).slice(0, 1).concat(sAll.items || [])
          : (sAll.top ? [sAll.top].concat(sAll.top.songs || []) : []).concat(sAll.items || []);
      } else sResults = arr || [];
      spinner($("#s-spin"), false);
      renderSearch();
    }).catch((e) => {
      spinner($("#s-spin"), false);
      toast("arama başarısız: " + e.message, true);
      renderSearch();
    });
  }
  $("#s-form").addEventListener("submit", (e) => { e.preventDefault(); clearTimeout(sTimer); doSearch(); });
  let sTimer = 0, sLastF = "";
  $("#s-q").addEventListener("input", () => {
    clearTimeout(sTimer);
    const q = $("#s-q").value.trim();
    // Link yapıştırılınca beklemeden aç; yazarken 0,6 sn durunca ara.
    if (/^(https?:\/\/)?([\w-]+\.)?(youtube\.com|youtu\.be)\//i.test(q)) return;
    if (q.length < 2) return;
    sTimer = setTimeout(() => doSearch(true), 600);
  });
  $$("#s-filter button").forEach((b) => b.addEventListener("click", () => {
    sFilter = b.dataset.f;
    $$("#s-filter button").forEach((x) => x.setAttribute("aria-pressed", String(x === b)));
    if ($("#s-q").value.trim()) doSearch();
  }));
  bindSongList($("#s-list"), () => sResults, () => ({ kind: "search" }), ".row, .scs-tr, .scs-user");

  // --- şarkı menüsü --------------------------------------------------------------------------------

  function closeMenu() {
    $$(".scrim:not(.a-out)").forEach((m) => {
      const t = ams("menu");
      if (!t) { m.remove(); return; }
      m.classList.add("a-out");
      setTimeout(() => m.remove(), t);
    });
  }
  function closeModal(m) {
    if (!m || m.classList.contains("a-out")) return;
    const t = ams("modal");
    if (!t) { m.remove(); return; }
    m.classList.add("a-out");
    setTimeout(() => m.remove(), t);
  }

  /** Sağ tık: satırın kendi ⋯ düğmesi varsa onu, yoksa yerine göre şarkı / liste menüsü. */
  let ctxAt = null;
  function ctxMenuAt(e) {
    const t = e.target;
    if (!t.closest) return;
    ctxAt = { x: e.clientX, y: e.clientY };
    try {
      const qrow = t.closest("#queue .row");
      if (qrow) { queueMenu(Number(qrow.dataset.i)); return; }
      const pl = t.closest("[data-pl]");
      if (pl) { openListMenu(pl.dataset.pl, !!pl.closest(".bnav") && sideItems()); return; }
      if (t.closest(".bnav")) { menu({ title: "Listeler", items: sideItems() }); return; }
      const more = t.closest(".row, .card, .tile, [data-h], [data-k]");
      const btn = more && more.querySelector("[data-act=more], [data-act=plmore], .more");
      if (btn) { btn.click(); return; }
      if (t.closest(".mini, #np, #sc-hero, #player .np") && S.cur) { openSongMenu(S.cur, { kind: "now" }); return; }
      if (t.closest("#sheet-hero, #sheet-bar, #sheet .sheet-head") && $("#sheet-more")) { $("#sheet-more").click(); return; }
    } finally { setTimeout(() => { ctxAt = null; }, 0); }
  }
  /** Sol menünün sağ tık öğeleri. */
  function sideItems() {
    return [
      acct.loggedIn && { g: "↻", t: "YouTube listelerini yenile", fn: syncAccount },
      sc.loggedIn && { g: "↻", t: "SoundCloud listelerini yenile", fn: scSync },
      { g: "＋", t: "Yeni liste", fn: () => $("#side-new").click() },
    ];
  }
  function queueMenu(i) {
    const s = queue[i];
    if (!s) return;
    const items = [
      { g: "▶", t: "Şimdi çal", fn: () => { FM.jump(i); setTimeout(poll, 100); } },
      { g: "↳", t: "Sıradaki yap", fn: () => queueNext(i) },
      { g: "≡", t: "Listeye ekle", fn: () => pickList([s]) },
      { g: "✕", t: "Sıradan çıkar", danger: true, fn: () => { FM.remove(i); queue.splice(i, 1); if (i < S.index) S.index--; renderQueue(); toast("✕ çıkarıldı: " + s.title); } },
    ];
    menu({ title: s.title, sub: s.artist, song: s, items });
  }

  /** m = { title, sub, song, items:[{g, t, sub, danger, fn}] } */
  function menu(m) {
    closeMenu();
    const sc = document.createElement("div");
    sc.className = "scrim";
    const items = m.items.filter(Boolean);
    sc.innerHTML = '<div class="menu">' +
      '<div class="menu-head">' + (m.song ? artHtml(m.song, m.remote) : "") +
      '<div class="t"><div class="nm">' + esc(m.title) + '</div><div class="ar">' + esc(m.sub || "") + "</div></div></div>" +
      items.map((it, i) => '<button class="it' + (it.danger ? " danger" : "") + '" type="button" data-i="' + i + '"><span class="g">' + it.g + "</span>" + esc(it.t) + (it.sub ? "<small>" + esc(it.sub) + "</small>" : "") + "</button>").join("") +
      "</div>";
    sc.addEventListener("click", (e) => {
      const b = e.target.closest("button.it");
      if (b) { closeMenu(); items[Number(b.dataset.i)].fn(); setTimeout(poll, 120); return; }
      if (e.target === sc) closeMenu();
    });
    document.body.appendChild(sc);
    if (ctxAt && DESKTOP) {
      // Sağ tıkla açıldıysa imlecin yanında küçük menü olarak dursun.
      sc.classList.add("is-ctx");
      const box = $(".menu", sc), r = box.getBoundingClientRect();
      box.style.left = Math.max(4, Math.min(ctxAt.x, innerWidth - r.width - 4)) + "px";
      box.style.top = Math.max(4, Math.min(ctxAt.y, innerHeight - r.height - 4)) + "px";
    }
  }

  function openSongMenu(s, ctx) {
    const known = lib.find((x) => x.id === s.id);
    const song = known ? Object.assign({}, s, known) : s;
    const items = [
      { g: "▶", t: "Şimdi çal", fn: () => enqueue([song], "now") },
      { g: "↳", t: "Sıradaki", fn: () => enqueue([song], "next") },
      { g: "＋", t: "Sıranın sonuna ekle", fn: () => enqueue([song], "end") },
    ];
    if (ctx && ctx.items && ctx.items.length > 1 && ctx.kind !== "search") {
      items.push({ g: "⏵", t: "Buradan itibaren çal", fn: () => enqueue(ctx.items, "replace", ctx.k) });
    }
    if (!song.local) {
      if (song.dl) items.push({ g: "✕", t: "İndirmeyi sil", fn: () => { FM.deleteDownload(song.id); toast("indirme silindi"); } });
      else items.push({ g: "↓", t: "İndir", fn: () => { const n = FM.download(JSON.stringify([song])); toast(n ? "↓ indiriliyor" : "zaten indiriliyor"); } });
    }
    items.push({ g: song.liked ? "♡" : "♥", t: song.liked ? "Beğeniyi kaldır" : "Beğen", fn: () => {
      FM.remember(JSON.stringify([song]));
      FM.like(song.id, !song.liked);
      toast(song.liked ? "beğeni kaldırıldı" : "♥ beğenildi");
    } });
    items.push({ g: "≡", t: "Listeye ekle", fn: () => pickList([song]) });
    if (ctx && ctx.kind === "pl" && ctx.pid) {
      items.push({ g: "−", t: "Listeden çıkar", danger: true, fn: () => { FM.plRemove(ctx.pid, ctx.k); reloadSheet(); toast("listeden çıkarıldı"); } });
    }
    if (known && ctx && ctx.kind === "lib") {
      items.push({ g: "✕", t: "Kitaplıktan sil", danger: true, fn: () => confirmDo("“" + song.title + "” kitaplıktan, listelerden ve indirmelerden silinsin mi?", () => { FM.forget(song.id); toast("silindi"); }) });
    }
    if (ctx && ctx.kind === "now" && queue.length) {
      items.push({ g: "✕", t: "Sırayı temizle", danger: true, fn: () => { FM.clearQueue(); toast("sıra temizlendi"); } });
    }
    menu({ title: song.title, sub: song.artist, song, remote: ctx && ctx.kind === "search" && !song.dl, items });
  }

  function pickList(songs) {
    const ls = J(FM.playlists(), []);
    menu({
      title: "LİSTEYE EKLE",
      sub: songs.length > 1 ? songs.length + " şarkı" : songs[0].title,
      items: [
        { g: "＋", t: "Yeni liste…", fn: () => ask("YENİ LİSTE", "", (name) => { FM.createPlaylist(name, JSON.stringify(songs)); toast("≡ " + name + " oluşturuldu"); renderLib(); }) },
      ].concat(ls.map((p) => ({ g: "≡", t: p.name, sub: p.count + " şarkı", fn: () => { FM.addToPlaylist(p.id, JSON.stringify(songs)); toast("≡ " + p.name + " listesine eklendi"); } }))),
    });
  }

  // --- küçük pencereler ----------------------------------------------------------------------------

  function ask(title, value, done, opts) {
    const o = opts || {};
    const m = document.createElement("div");
    m.className = "modal";
    m.innerHTML = '<form class="modal-box"><h3>' + esc(title) + '</h3><input type="text" spellcheck="false" autocomplete="off" placeholder="' + esc(o.placeholder || "isim") + '" />' +
      '<div class="row-btns"><button class="btn btn-ghost" type="button" data-x>VAZGEÇ</button><button class="btn btn-solid" type="submit">' + esc(o.ok || "TAMAM") + "</button></div></form>";
    const inp = $("input", m);
    inp.value = value || "";
    m.addEventListener("click", (e) => { if (e.target === m || e.target.closest("[data-x]")) closeModal(m); });
    $("form", m).addEventListener("submit", (e) => {
      e.preventDefault();
      const v = inp.value.trim();
      if (!v) { inp.focus(); return; }
      closeModal(m);
      done(v);
    });
    document.body.appendChild(m);
    setTimeout(() => { inp.focus(); inp.select(); }, 30);
  }

  function confirmDo(text, fn) {
    const m = document.createElement("div");
    m.className = "modal";
    m.innerHTML = '<div class="modal-box"><h3>EMİN MİSİN?</h3><p class="panel-desc" style="margin:0">' + esc(text) + '</p>' +
      '<div class="row-btns"><button class="btn btn-ghost" type="button" data-x>VAZGEÇ</button><button class="btn btn-danger" type="button" data-ok>SİL</button></div></div>';
    m.addEventListener("click", (e) => {
      if (e.target.closest("[data-ok]")) { closeModal(m); fn(); setTimeout(poll, 120); return; }
      if (e.target === m || e.target.closest("[data-x]")) closeModal(m);
    });
    document.body.appendChild(m);
  }

  // --- spinner (ULL-Bot: ■ Cooking… ░▒▓█▓▒░░ 3s) ----------------------------------------------

  const VERBS = ["Aranıyor", "Kazılıyor", "Plaklar karıştırılıyor", "Frekans ayarlanıyor", "Kasetler sarılıyor", "Dalga boyu ölçülüyor", "Ritim yakalanıyor"];
  const BOUNCE = ["▄", "■", "▀", "■"];
  const PULSE = "░▒▓█▓▒░░░░";
  const spins = new Map();

  function spinner(node, on) {
    const cur = spins.get(node);
    if (!on) {
      if (cur) { clearInterval(cur.t1); clearInterval(cur.t2); spins.delete(node); }
      node.textContent = "";
      return;
    }
    if (cur) return;
    node.innerHTML = '<span class="glyph"></span><span class="verb"></span><span class="bar"></span><span class="secs"></span>';
    const [glyph, verb, bar, secs] = node.children;
    const started = performance.now();
    let frame = 0;
    const nextVerb = () => { verb.textContent = VERBS[(Math.random() * VERBS.length) | 0] + "…"; };
    const tick = () => {
      glyph.textContent = BOUNCE[frame % BOUNCE.length];
      let s = "";
      for (let j = 0; j < 8; j++) s += PULSE[(((j - frame) % PULSE.length) + PULSE.length) % PULSE.length];
      bar.textContent = s;
      secs.textContent = Math.floor((performance.now() - started) / 1000) + "s";
      frame++;
    };
    nextVerb(); tick();
    spins.set(node, { t1: setInterval(tick, 110), t2: setInterval(nextVerb, 1800) });
  }

  // --- HESAP ------------------------------------------------------------------------------------------

  let acct = J(safe(() => FM.account(), "{}"), { loggedIn: false });
  let arev = -1;
  let syncBusy = false;
  // SoundCloud (sadece masaüstünde); renderAccount da kullandığı için burada tanımlı.
  let sc = HAS_SC ? J(safe(() => FM.scAccount(), "{}"), { loggedIn: false }) : { loggedIn: false };
  let screv = -1;
  let scBusy = false;

  function renderAccount() {
    $("#acct-out").hidden = !!acct.loggedIn;
    $("#acct-in").hidden = !acct.loggedIn;
    $("#acct-badge").textContent = acct.loggedIn ? "BAĞLI" : "GİRİŞ YOK";
    $("#sm-acct").textContent = acct.loggedIn ? (acct.name || "bağlı") + (acct.handle ? " · " + acct.handle : "") : "giriş yapılmadı";
    $("#acct-badge").className = "badge" + (acct.loggedIn ? " red" : "");
    $("#me").classList.toggle("is-in", !!acct.loggedIn);
    const ma = $("#me-art");
    const mp = (acct.loggedIn && acct.photo) || "";
    if (ma.dataset.src !== mp) {
      ma.dataset.src = mp;
      ma.innerHTML = mp ? '<img src="' + esc(mp) + '" onerror="this.remove()" alt="">' : "";
    }
    if (HAS_SC && typeof renderSc === "function") renderSc();
    if (!acct.loggedIn) return;
    $("#acct-name").textContent = acct.name || "YouTube hesabı";
    const when = acct.syncedAt ? "son eşitleme " + new Date(acct.syncedAt).toLocaleString("tr-TR", { day: "numeric", month: "short", hour: "2-digit", minute: "2-digit" }) : "henüz eşitlenmedi";
    $("#acct-sub").textContent = (acct.handle ? acct.handle + " · " : "") + (S.syncing ? "eşitleniyor " + S.syncing : when);
    const ph = $("#acct-photo");
    const want = acct.photo || "";
    if (ph.dataset.src !== want) {
      ph.dataset.src = want;
      ph.innerHTML = want ? '<img src="' + esc(want) + '" onerror="this.remove()" alt="">' : "";
    }
    $("#acct-sync").disabled = syncBusy;
  }

  function syncAccount() {
    if (syncBusy) return;
    if (!S.online) { toast("internet yok", true); return; }
    syncBusy = true;
    renderAccount();
    spinner($("#acct-spin"), true);
    call("syncAccount").then((d) => {
      toast("↻ " + d.lists + " liste · " + d.songs + " şarkı eşitlendi");
      libMode = "lists";
      if (tab === "lib") renderLib();
    }).catch((e) => toast("eşitlenemedi: " + e.message, true)).finally(() => {
      syncBusy = false;
      spinner($("#acct-spin"), false);
      acct = J(FM.account(), acct);
      renderAccount();
    });
  }

  /**
   * Masaüstü: giriş sayfası varsayılan tarayıcıda açılır, uygulama oturum açılmasını
   * bekler. Beklerken düğmeye tekrar basmak girişi iptal eder.
   */
  function desktopLogin(btn, name, onDone) {
    if (btn.dataset.busy) { FM.loginCancel(); return; }
    btn.dataset.busy = "1";
    const label = btn.textContent;
    btn.textContent = "TARAYICIDA GİRİŞ BEKLENİYOR… (İPTAL)";
    toast("tarayıcında " + name + " hesabına giriş yap");
    call(name === "SoundCloud" ? "scLogin" : "login").then((d) => {
      if (!d.ok) toast("giriş tamamlanmadı");
      onDone(d.ok);
    }).catch((e) => toast("giriş: " + e.message, true)).finally(() => {
      delete btn.dataset.busy;
      btn.textContent = label;
    });
  }

  $("#acct-login").addEventListener("click", () => {
    if (!S.online) { toast("internet yok", true); return; }
    if (DESKTOP) {
      if (settingsOpen && setPage !== "acct") openSub("acct");
      desktopLogin($("#acct-login"), "YouTube", () => { acct = J(FM.account(), acct); renderAccount(); });
      return;
    }
    FM.login();
  });
  // Bağlantıyı yenile: giriş akışını yeniden çalıştır (tarayıcıda zaten girişliysen hemen biter, taze çerez alınır).
  $("#acct-relink").addEventListener("click", () => {
    if (!S.online) { toast("internet yok", true); return; }
    if (DESKTOP) {
      desktopLogin($("#acct-relink"), "YouTube", (ok) => {
        acct = J(FM.account(), acct); renderAccount();
        if (ok) { toast("⟲ YouTube bağlantısı yenilendi — eşitleniyor"); syncAccount(); }
      });
      return;
    }
    FM.login();
  });
  $("#acct-logout").addEventListener("click", () => confirmDo("YouTube hesabından çıkılsın mı? Eşitlenmiş listeler ve indirilenler " + DEV + "da kalır.", () => {
    FM.logout();
    acct = J(FM.account(), { loggedIn: false });
    renderAccount();
    toast("çıkış yapıldı");
  }));
  $("#acct-sync").addEventListener("click", syncAccount);

  // --- SOUNDCLOUD (masaüstü) ---------------------------------------------------------------------

  function renderSc() {
    if (!HAS_SC) return;
    $("#sc-out").hidden = !!sc.loggedIn;
    $("#sc-in").hidden = !sc.loggedIn;
    $("#sc-badge").textContent = sc.loggedIn ? "BAĞLI" : "GİRİŞ YOK";
    $("#sc-badge").className = "badge" + (sc.loggedIn ? " red" : "");
    const parts = [];
    if (acct.loggedIn) parts.push("YT: " + (acct.name || "bağlı"));
    if (sc.loggedIn) parts.push("SC: " + (sc.name || "bağlı"));
    $("#sm-acct").textContent = parts.length ? parts.join(" · ") : "YouTube Music, SoundCloud";
    if (!sc.loggedIn) return;
    $("#sc-name").textContent = sc.name || "SoundCloud hesabı";
    const when = sc.syncedAt ? "son eşitleme " + new Date(sc.syncedAt).toLocaleString("tr-TR", { day: "numeric", month: "short", hour: "2-digit", minute: "2-digit" }) : "henüz eşitlenmedi";
    $("#sc-sub").textContent = (sc.handle ? sc.handle + " · " : "") + (S.scSyncing ? "eşitleniyor " + S.scSyncing : when);
    const ph = $("#sc-photo");
    const want = sc.photo || "";
    if (ph.dataset.src !== want) {
      ph.dataset.src = want;
      ph.innerHTML = want ? '<img src="' + esc(want) + '" onerror="this.remove()" alt="">' : "";
    }
    $("#sc-sync").disabled = scBusy;
  }

  function scSync() {
    if (scBusy) return;
    if (!S.online) { toast("internet yok", true); return; }
    scBusy = true;
    renderSc();
    spinner($("#sc-spin"), true);
    call("scSync").then((d) => {
      toast("↻ SoundCloud: " + d.lists + " liste · " + d.songs + " şarkı");
      libMode = "lists";
      if (tab === "lib") renderLib();
    }).catch((e) => toast("eşitlenemedi: " + e.message, true)).finally(() => {
      scBusy = false;
      spinner($("#sc-spin"), false);
      sc = J(FM.scAccount(), sc);
      renderSc();
    });
  }

  if (HAS_SC) {
    $("#sc-login").addEventListener("click", () => {
      if (!S.online) { toast("internet yok", true); return; }
      const done = (ok) => {
        sc = J(FM.scAccount(), sc);
        renderSc();
        if (ok) { toast("◉ SoundCloud bağlandı — kitaplık eşitleniyor"); scSync(); }
      };
      if (DESKTOP) { desktopLogin($("#sc-login"), "SoundCloud", done); return; }
      // Android: SoundCloud'un giriş sayfası uygulama içinde açılır.
      call("scLogin").then((d) => done(d.ok)).catch((e) => toast("giriş: " + e.message, true));
    });
    $("#sc-sync").addEventListener("click", scSync);
    $("#sc-relink").addEventListener("click", () => {
      if (!S.online) { toast("internet yok", true); return; }
      const done = (ok) => {
        sc = J(FM.scAccount(), sc); renderSc();
        if (ok) { toast("⟲ SoundCloud bağlantısı yenilendi — eşitleniyor"); scSync(); }
      };
      if (DESKTOP) { desktopLogin($("#sc-relink"), "SoundCloud", done); return; }
      call("scLogin").then((d) => done(d.ok)).catch((e) => toast("giriş: " + e.message, true));
    });
    $("#sc-logout").addEventListener("click", () => confirmDo("SoundCloud hesabından çıkılsın mı? Eşitlenmiş listeler ve indirilenler bilgisayarda kalır.", () => {
      FM.scLogout();
      sc = J(FM.scAccount(), { loggedIn: false });
      renderSc();
      toast("çıkış yapıldı");
    }));
  }
  // Profil: YouTube Music ve (masaüstünde) SoundCloud hesapları birlikte.
  $("#me").addEventListener("click", () => {
    const items = acct.loggedIn ? [
      { g: "▶", t: "YouTube Music · " + (acct.name || acct.handle || "hesap"), fn: () => { openSettings(); openSub("acct"); } },
      { g: "↻", t: "YouTube kitaplığını eşitle", fn: syncAccount },
      { g: "⏻", t: "YouTube'dan çıkış yap", danger: true, fn: () => $("#acct-logout").click() },
    ] : [{ g: "◉", t: "YouTube ile giriş yap", fn: () => $("#acct-login").click() }];
    if (HAS_SC) {
      if (sc.loggedIn) items.push(
        { g: "☁", t: "SoundCloud · " + (sc.name || sc.handle || "hesap"), fn: () => { openSettings(); openSub("acct"); } },
        { g: "↻", t: "SoundCloud kitaplığını eşitle", fn: scSync },
        { g: "⏻", t: "SoundCloud'dan çıkış yap", danger: true, fn: () => $("#sc-logout").click() },
      );
      else items.push({ g: "☁", t: "SoundCloud ile giriş yap", fn: () => $("#sc-login").click() });
    }
    items.push({ g: "⌂", t: "Ana sayfayı yenile", fn: () => loadHome(true) }, { g: "⚙", t: "Ayarlar", fn: openSettings });
    menu({
      title: acct.loggedIn ? acct.name || "YouTube hesabı" : sc.loggedIn ? sc.name || "SoundCloud hesabı" : "Giriş yapılmadı",
      sub: [acct.loggedIn && (acct.handle || "YouTube Music"), HAS_SC && sc.loggedIn && (sc.handle || "SoundCloud")].filter(Boolean).join(" · "),
      song: acct.photo || sc.photo ? { thumb: acct.photo || sc.photo } : null, remote: true,
      items,
    });
  });

  // --- AYAR ------------------------------------------------------------------------------------------

  function renderPrefs() {
    $$("[data-pref]").forEach((seg) => {
      const v = prefs[seg.dataset.pref];
      $$("button", seg).forEach((b) => b.setAttribute("aria-pressed", String(b.dataset.v === v)));
    });
    $$("[data-pref-switch]").forEach((sw) => sw.setAttribute("aria-checked", String(prefs[sw.dataset.prefSwitch] === "true")));
    const dc = $("#dc-appid");
    if (dc && document.activeElement !== dc) dc.value = prefs.discordAppId || "";
  }
  /** Discord bağlantı durumu (masaüstü): ayar sayfası açıkken yenilenir. */
  function pollDiscord() {
    if (!settingsOpen || setPage !== "discord" || typeof FM.discordStatus !== "function") return;
    $("#dc-badge").textContent = safe(() => FM.discordStatus(), "—");
    setTimeout(pollDiscord, 1500);
  }
  $("#dc-appid").addEventListener("change", (e) => {
    const v = e.target.value.replace(/\D/g, "");
    e.target.value = v;
    prefs.discordAppId = v;
    FM.setPref("discordAppId", v);
  });
  $$("[data-pref]").forEach((seg) => seg.addEventListener("click", (e) => {
    const b = e.target.closest("button");
    if (!b) return;
    prefs[seg.dataset.pref] = b.dataset.v;
    FM.setPref(seg.dataset.pref, b.dataset.v);
    renderPrefs();
  }));
  $$("[data-pref-switch]").forEach((sw) => sw.addEventListener("click", () => {
    const k = sw.dataset.prefSwitch;
    prefs[k] = prefs[k] === "true" ? "false" : "true";
    FM.setPref(k, prefs[k]);
    renderPrefs();
    if (k === "radio") { qs.rev = -1; if (prefs.radio === "true") FM.refreshSuggestions(); qsTick(); }
  }));

  // --- dinleme istatistikleri (sayım ve hesap Stats.kt'de; düzen bilgisayardaki sayfayla aynı) ------------

  const LS = { month: ["son 30 günde", "önceki 30 güne göre"], week: ["son 7 günde", "önceki 7 güne göre"], year: ["son 12 ayda", "önceki 12 aya göre"], all: ["", ""] };
  const DAYS = ["Pazartesi", "Salı", "Çarşamba", "Perşembe", "Cuma", "Cumartesi", "Pazar"];
  const SHORT_DAYS = ["Pzt", "Sal", "Çar", "Per", "Cum", "Cmt", "Paz"];
  const PARTS = [["Gece", 0, 6, "Gece kuşu"], ["Sabah", 6, 12, "Erkenci"], ["Öğleden sonra", 12, 18, "Gündüz dinleyicisi"], ["Akşam", 18, 24, "Akşam dinleyicisi"]];
  const ls = { range: "month", songs: [], artists: [], rev: -1, sync: "" };
  /** 5400000 → "1 sa 30 dk" */
  function span(ms) {
    const all = Math.floor(ms / 60000), h = Math.floor(all / 60), m = all % 60;
    if (!all) return ms > 0 ? "1 dk'dan az" : "0 dk";
    return h ? h + " sa" + (m && h < 100 ? " " + m + " dk" : "") : m + " dk";
  }
  const pct = (part, all) => (all > 0 ? Math.round((part * 100) / all) : 0);
  const sum = (a) => a.reduce((x, y) => x + y, 0);
  const topAt = (a) => a.indexOf(Math.max(...a));

  function renderListening() {
    const range = ls.range;
    $$("#ls-range button").forEach((b) => b.setAttribute("aria-pressed", String(b.dataset.r === range)));
    call("listening", range).then((s) => { if (ls.range === range) { ls.rev = s.rev; $("#ls-body").innerHTML = listeningHtml(s, range); } })
      .catch((e) => toast("istatistikler okunamadı: " + e.message, true));
  }
  /** Başka cihazda dinlenmiş, bu kitaplıkta olmayan şarkı. */
  const afar = (t) => ({ id: t.song, title: t.title, artist: t.artist, thumb: t.song.startsWith("yt:") ? "https://i.ytimg.com/vi/" + encodeURIComponent(t.song.slice(3)) + "/mqdefault.jpg" : "" });
  /** Yarım saniyede bir: eşleştirme isteği geldi mi, kayıtlar değişti mi? */
  function syncTick() {
    const s = S.sync;
    if (!s) return;
    const code = s.pair && s.pair.state === "code" ? s.pair.code : "";
    if (code && code !== ls.code) { closePlayer(); closeSheetAll(); openStats(); }
    ls.code = code;
    if (!settingsOpen || setPage !== "stats") return;
    if (ls.rev !== -1 && S.strev !== ls.rev) { ls.rev = -1; renderListening(); }
    renderSync();
  }
  function renderSync() {
    const s = S.sync;
    if (!s) return;
    const el = $("#ls-sync"), p = s.pair;
    const dev = (name, hint, btn) => '<div class="ls-dev"><div>' + esc(name) + "<small>" + esc(hint) + "</small></div>" + btn + "</div>";
    const say = (t) => '<p class="ls-say">' + esc(t) + "</p>";
    let h;
    if (!s.signed) h = say("YouTube hesabına giriş yap: aynı hesaptaki ve aynı ağdaki cihazlarının istatistikleri birleşsin.");
    else if (p && p.state === "code") h = say(p.name + " ile eşleşiyor. İki cihazda da bu kod mu yazıyor?") + '<div class="ls-code">' + esc(p.code.slice(0, 3) + " " + p.code.slice(3)) + "</div>" +
      '<div class="row-btns"><button class="btn btn-solid" type="button" data-sy="yes">AYNI, EŞLEŞTİR</button><button class="btn" type="button" data-sy="no">FARKLI</button></div>';
    else if (p && p.state === "wait") h = say(p.name + " cihazına bağlanılıyor…");
    else if (p && p.state === "yes") h = say(p.name + " cihazının onayı bekleniyor…");
    else if (p) h = say(p.state === "done" ? "✓ " + p.name + " eşleşti. Bundan sonra uygulama kapalıyken de eşitlenir." : p.name + " eşleşmedi: " + p.state) +
      '<div class="row-btns" style="margin-top:.8rem"><button class="btn" type="button" data-sy="no">TAMAM</button></div>';
    else h = (s.peers.length ? "" : say(s.near.length ? "Bir kez eşleştir; istatistikler iki cihazda da aynı olur." : "Öteki cihazında da Flux Music'i aç: aynı ağda ve aynı YouTube hesabındaysa burada görünür.")) +
      s.peers.map((x) => dev(x.name, x.status || (x.live ? "● bağlı, anında eşitleniyor" : x.at ? "şu an ağda değil · son: " + ago(new Date(x.at).toISOString()) : "henüz bağlanmadı"),
        '<button class="btn btn-ghost" type="button" data-sy="forget" data-id="' + esc(x.id) + '">KALDIR</button>')).join("") +
      s.near.map((x) => dev(x.name, "aynı ağda, aynı hesapta", '<button class="btn btn-solid" type="button" data-sy="ask" data-id="' + esc(x.id) + '">EŞLEŞTİR</button>')).join("");
    h = '<div class="panel"><div class="panel-head"><h2>CİHAZLAR</h2></div>' + h + "</div>";
    if (h === ls.sync) return;
    ls.sync = h;
    el.innerHTML = h;
    // Eşleştirilecek bir şey varken üstte, sonra altta.
    el.classList.toggle("is-first", !!p || (!s.peers.length && s.near.length > 0));
  }
  $("#ls-sync").addEventListener("click", (e) => {
    const b = e.target.closest("[data-sy]");
    if (!b) return;
    const k = b.dataset.sy, id = b.dataset.id;
    if (k === "ask") FM.syncAsk(id);
    else if (k === "forget") { confirmDo("Bu cihazla eşitleme dursun mu? Şimdiye kadar birleşen istatistikler iki cihazda da kalır.", () => { FM.syncForget(id); setTimeout(poll, 120); }); return; }
    else FM.syncAnswer(k === "yes");
    setTimeout(poll, 120);
  });
  function listeningHtml(s, range) {
    ls.songs = s.topSongs.map((t) => t.lib || afar(t));
    ls.artists = s.topArtists;
    const note = '<p class="note">Flux Music\'te çaldıklarından sayılır; yalnız eşleştirdiğin cihazlara gider.</p>';
    if (s.empty) return '<div class="empty-box">birkaç şarkı çal: neyi, ne zaman, ne kadar dinlediğin burada birikir</div>' + note;
    const panel = (title, body) => '<div class="panel"><div class="panel-head"><h2>' + title + "</h2></div>" + body + "</div>";
    const tile = (n, v, d) => '<div class="panel ls-tile"><span>' + n + "</span><b>" + v + "</b><small>" + d + "</small></div>";
    const fact = (n, v) => "<div><span>" + n + "</span><b>" + esc(v) + "</b></div>";
    const diff = s.before ? pct(s.ms - s.before, s.before) : null;
    let h = '<div class="panel ls-hero"><b>' + span(s.ms) + "</b><span>dinledin · " + (range === "all" ? esc(s.since) + " gününden beri" : LS[range][0]) + "</span>" +
      (diff === null ? "" : '<small class="' + (diff < 0 ? "" : "red") + '">' + (diff < 0 ? "↓" : "↑") + " %" + Math.abs(diff) + " " + LS[range][1] + "</small>") + "</div>" +
      '<div class="ls-tiles">' + tile("DİNLEME", s.plays, "en az 30 sn duyulan") + tile("ŞARKI", s.songs, s.fresh + " yeni") + tile("SANATÇI", s.artists, "&nbsp;") +
      tile("GÜN SERİSİ", s.streak, "en uzun: " + s.streakBest) + "</div>";
    if (!s.ms) h += '<div class="empty-box">bu dönemde bir şey çalınmadı</div>';
    else {
      const vals = s.bars.map((b) => b.ms), most = Math.max(...vals, 1), busy = s.bars[topAt(vals)];
      const unit = /^\d{4}$/.test(busy.label) ? ["YILLIK", "YIL"] : busy.full.split(" ").length > 2 ? ["GÜNLÜK", "GÜN"] : ["AYLIK", "AY"];
      const many = s.bars.length > 16;
      h += panel("DİNLEME HAREKETİ", '<div class="ls-facts">' + fact(unit[0] + " ORTALAMA", span(s.ms / s.bars.length)) + fact("EN YOĞUN " + unit[1], busy.full + " · " + span(busy.ms)) + "</div>" +
        '<div class="ls-bars' + (many ? " is-many" : "") + '">' + s.bars.map((b, i) =>
          '<div title="' + esc(b.full + ": " + span(b.ms)) + '"><p><i class="' + (b.ms === most ? "top" : b.ms ? "" : "none") + '" style="height:' + (b.ms * 100) / most + '%"></i></p><span>' +
          (many && (s.bars.length - 1 - i) % 5 ? "" : esc(b.label)) + "</span></div>").join("") + "</div>");
      const rank = (k, t, row) => '<div class="ls-rank"><em>' + (k + 1) + "</em>" + row + "<span>" + t.plays + " kez<small>" + span(t.ms) + "</small></span></div>";
      h += panel("EN ÇOK DİNLENEN ŞARKILAR", '<div id="ls-songs">' + s.topSongs.map((t, k) => rank(k, t, songRow(ls.songs[k], k, { sub: t.artist || "—", remote: !t.lib }))).join("") + "</div>");
      h += panel("EN ÇOK DİNLENEN SANATÇILAR", s.topArtists.map((t, k) => rank(k, t, '<button class="row" type="button" data-artist="' + k + '">' + (lib.some((x) => x.id === t.song) ? artHtml({ id: t.song }) : artHtml(afar(t), true)) +
        '<div class="t"><div class="nm">' + esc(t.title) + '</div><div class="ls-share"><i style="width:' + pct(t.ms, s.ms) + '%"></i></div></div></button>')).join(""));
      const at = (d, a, b) => sum(s.hours.slice(d * 24 + a, d * 24 + b));
      const week = [0, 1, 2, 3, 4, 5, 6];
      const parts = PARTS.map((p) => sum(week.map((d) => at(d, p[1], p[2])))), best = topAt(parts);
      h += panel("GÜNÜN HANGİ VAKTİ", '<div class="ls-who">' + PARTS[best][3] + "</div>" + PARTS.map((p, i) =>
        '<div class="ls-part' + (i === best ? " top" : "") + '"><p>' + p[0] + "<span>" + pad(p[1]) + "–" + pad(p[2]) + " · %" + pct(parts[i], s.ms) + '</span></p><div class="ls-share"><i style="width:' + pct(parts[i], s.ms) + '%"></i></div></div>').join(""));
      const hot = Math.max(...s.hours, 1);
      h += panel("HAFTANIN SAATLERİ", '<div class="ls-facts">' + fact("EN YOĞUN GÜN", DAYS[topAt(week.map((d) => at(d, 0, 24)))]) +
        fact("EN YOĞUN SAAT", pad(topAt(Array.from({ length: 24 }, (_, x) => sum(week.map((d) => s.hours[d * 24 + x]))))) + ".00") + "</div>" +
        '<div class="ls-heat">' + week.map((d) => "<span>" + SHORT_DAYS[d] + "</span>" + Array.from({ length: 24 }, (_, x) => {
          const ms = s.hours[d * 24 + x];
          return '<i title="' + DAYS[d] + " " + pad(x) + ".00: " + span(ms) + '"' + (ms ? ' style="background:rgba(255,42,61,' + (0.2 + (0.8 * ms) / hot).toFixed(2) + ')"' : "") + "></i>";
        }).join("")).join("") + "<span></span>" + [0, 6, 12, 18].map((x) => "<small>" + pad(x) + "</small>").join("") + "</div>");
    }
    return h + note + '<button class="btn btn-danger" type="button" id="ls-clear">GEÇMİŞİ SİL</button>';
  }
  $("#ls-range").addEventListener("click", (e) => {
    const b = e.target.closest("button");
    if (b) { ls.range = b.dataset.r; renderListening(); }
  });
  $("#ls-body").addEventListener("click", (e) => {
    const a = e.target.closest("[data-artist]");
    if (a) openArtistByName(ls.artists[a.dataset.artist].title);
    if (e.target.closest("#ls-clear")) {
      confirmDo("Bütün dinleme geçmişi bu telefondan ve eşleşen cihazlardan silinecek, istatistikler sıfırdan başlayacak. Kitaplığın ve listelerin değişmez.", () =>
        call("clearListening").then(() => { renderListening(); toast("dinleme geçmişi silindi"); }).catch((x) => toast("silinemedi: " + x.message, true)));
    }
  });
  bindSongList($("#ls-body"), () => ls.songs, () => ({ kind: "home" }), ".row[data-k]");

  function renderStats() {
    const st = J(FM.stats(), {});
    $("#st-bytes").textContent = bytes(st.bytes || 0) + " · " + (st.downloaded || 0) + " şarkı";
    $("#sm-dl").textContent = (st.downloaded || 0) + " şarkı indirili · " + bytes(st.bytes || 0);
    $("#st-local").textContent = (st.local || 0) + " şarkı";
  }

  const DL_STATE = { wait: "bekliyor", run: "", done: "✓ indi", error: "hata" };
  function renderDownloads() {
    const d = J(FM.downloads(), []);
    const active = d.filter((x) => x.state === "wait" || x.state === "run").length;
    $("#dl-count").textContent = active ? active + " aktif" : String(d.length);
    $("#dl-list").innerHTML = d.length ? d.slice(0, 60).map((x) =>
      '<div class="dl-row ' + x.state + '"><span class="nm">' + esc(x.title) + "</span>" +
      (x.state === "run" ? '<span class="pb"><i style="width:' + Math.round(x.progress * 100) + '%"></i></span><span class="st">%' + Math.round(x.progress * 100) + "</span>" :
        '<span class="st">' + (x.state === "error" ? esc(x.error || "hata") : DL_STATE[x.state]) + "</span>") +
      "</div>").join("") : '<p class="muted mono" style="font-size:.78rem;margin:.2rem 0 0">indirme yok</p>';
  }
  $("#dl-clear").addEventListener("click", () => { FM.dlClear(); renderDownloads(); });
  $("#dl-cancel").addEventListener("click", () => { FM.dlCancel(); renderDownloads(); toast("indirmeler durduruldu"); });

  $("#scan").addEventListener("click", () => {
    const b = $("#scan");
    if (b.disabled) return;
    const html = b.innerHTML;
    b.disabled = true;
    b.textContent = "TARANIYOR…";
    call("scanLocal").then((d) => {
      toast("◆ " + d.count + " yerel şarkı bulundu");
      renderStats();
    }).catch((e) => toast(e.message, true)).finally(() => {
      b.disabled = false;
      b.innerHTML = html;
    });
  });

  // Masaüstü: klasörler (sistemin kendi klasör seçme penceresi açılır).
  function renderDirs() {
    if (!DESKTOP) return;
    const d = J(safe(() => FM.dirs(), "{}"), {});
    $("#dl-dir").textContent = d.dl || "—";
    $("#local-dir").textContent = d.local || "—";
  }
  function pickDir(btn, what, done) {
    if (btn.disabled) return;
    btn.disabled = true;
    call(what).then((d) => { if (d.path) done(d); }).catch((e) => toast(e.message, true))
      .finally(() => { btn.disabled = false; renderDirs(); renderStats(); });
  }
  if (DESKTOP) {
    $("#dl-dir-pick").addEventListener("click", () => pickDir($("#dl-dir-pick"), "pickDlDir", () => toast("↓ yeni indirmeler bu klasöre")));
    $("#local-pick").addEventListener("click", () => {
      if (settingsOpen && setPage !== "local") openSub("local");
      else if (!settingsOpen) { openSettings(); openSub("local"); }
      pickDir($("#local-pick"), "pickLocalDir", (d) => toast("◆ " + d.count + " yerel şarkı bulundu"));
    });
  }

  function renderUpdate() {
    const u = S.update;
    if (!u) return;
    const btn = $("#upd-install");
    const cur = "kurulu: <b>v" + esc(u.current) + "</b>";
    btn.hidden = !(u.phase === "available" || u.phase === "ready" || (u.phase === "error" && u.latest));
    btn.textContent = u.phase === "ready" ? "YENİDEN BAŞLAT VE GÜNCELLE" : "İNDİR VE KUR " + (u.latest || "");
    $("#upd-bar").hidden = !(u.phase === "downloading" || u.phase === "installing");
    $("#upd-fill").style.width = Math.round((u.progress || 0) * 100) + "%";
    const fresh = u.phase === "available" || u.phase === "ready";
    $("#upd-badge").hidden = !fresh;
    $("#sm-upd").innerHTML = "kurulu v" + esc(u.current) + (fresh ? ' · yeni: <b class="red">' + esc(u.latest) + "</b>" : "");
    $("#upd-check").disabled = u.phase === "checking" || u.phase === "downloading";
    const notes = $("#upd-notes");
    notes.hidden = !(u.phase === "available" && u.notes);
    notes.textContent = u.notes || "";
    $("#upd-info").innerHTML = {
      idle: cur,
      checking: cur + " · kontrol ediliyor…",
      latest: cur + " · <b>güncel</b>" + (u.latest ? " (son: " + esc(u.latest) + ")" : ""),
      available: cur + " · yeni sürüm <b class=\"red\">" + esc(u.latest) + "</b>",
      downloading: cur + " · indiriliyor %" + Math.round((u.progress || 0) * 100),
      installing: cur + " · kuruluyor…",
      ready: cur + " · <b class=\"red\">" + esc(u.latest) + "</b> indirildi, yeniden başlatınca geçer",
      error: cur + " · <span class=\"red\">" + esc(u.error || "hata") + "</span>",
    }[u.phase] || cur;
    // Sekmede küçük kırmızı nokta: yeni sürüm var.
    const t = $("#gear");
    let dot = t.querySelector(".upd");
    if (fresh && !dot) { dot = document.createElement("span"); dot.className = "upd"; t.appendChild(dot); }
    if (!fresh && dot) dot.remove();
  }
  // Açılışta: yeni sürüm varsa ekranda sor (şimdi güncelle / sonra). "Sonra" bu açılış için.
  let updAsked = false, updModal = null, readyAsked = false;
  function updatePrompt() {
    const u = S.update;
    if (!u) return;
    if (updModal && (u.phase === "downloading" || u.phase === "installing")) {
      $(".upd-p", updModal).textContent = u.phase === "installing" ? "kuruluyor…" : "indiriliyor %" + Math.round((u.progress || 0) * 100);
      return;
    }
    if (updModal && u.phase === "error") { $(".upd-p", updModal).textContent = "hata: " + (u.error || "?"); $("[data-ok]", updModal).hidden = false; $("[data-ok]", updModal).textContent = "TEKRAR DENE"; return; }
    if (u.phase === "ready" && u.auto && !updModal) {
      // Arka planda kendiliğinden kuruldu: yeniden başlatmayı sor (bir kez).
      if (readyAsked) return;
      readyAsked = true;
      const m = document.createElement("div");
      m.className = "modal";
      m.innerHTML = '<div class="modal-box upd-box"><h3>GÜNCELLEME HAZIR: ' + esc(u.latest) + '</h3>' +
        '<p class="panel-desc" style="margin:0">Yeni sürüm indirildi. Şimdi yeniden başlatabilir ya da sonra kapatıp açınca geçmesini bekleyebilirsin.</p>' +
        (u.notes ? '<pre class="upd-n">' + esc(u.notes.slice(0, 600)) + "</pre>" : "") +
        '<div class="row-btns"><button class="btn btn-ghost" type="button" data-x>SONRA</button><button class="btn btn-solid" type="button" data-ok>YENİDEN BAŞLAT</button></div></div>';
      m.addEventListener("click", (e) => {
        if (e.target.closest("[data-ok]")) { closeModal(m); toast("yeniden başlatılıyor…"); FM.restartApp(); }
        else if (e.target.closest("[data-x]")) closeModal(m);
      });
      document.body.appendChild(m);
      return;
    }
    if (u.phase === "ready" && !u.auto) {
      if (updModal) closeModal(updModal);
      updModal = null;
      toast("güncellendi, yeniden başlatılıyor…");
      if (FM.restartApp) FM.restartApp();
      S.update.phase = "idle";
      return;
    }
    if (updAsked || u.phase !== "available" || (DESKTOP && u.canInstall === false)) return;
    if (DESKTOP && prefs.autoUpdate === "true") return; // otomatik güncelleme kendisi indirip kuruyor
    updAsked = true;
    const m = document.createElement("div");
    m.className = "modal";
    m.innerHTML = '<div class="modal-box upd-box"><h3>YENİ SÜRÜM: ' + esc(u.latest) + '</h3>' +
      '<p class="panel-desc" style="margin:0">Kurulu: v' + esc(u.current) + '. Kitaplığın, listelerin ve indirdiklerin yerinde kalır.</p>' +
      (u.notes ? '<pre class="upd-n">' + esc(u.notes.slice(0, 600)) + "</pre>" : "") + '<p class="panel-desc upd-p" style="margin:0"></p>' +
      '<div class="row-btns"><button class="btn btn-ghost" type="button" data-x>SONRA</button><button class="btn btn-solid" type="button" data-ok>ŞİMDİ GÜNCELLE</button></div></div>';
    m.addEventListener("click", (e) => {
      if (e.target.closest("[data-ok]")) {
        FM.installUpdate(); setTimeout(poll, 150);
        $("[data-ok]", m).hidden = true; $("[data-x]", m).textContent = "ARKA PLANDA";
        $(".upd-p", m).textContent = "indiriliyor…";
        updModal = m;
        return;
      }
      if (e.target.closest("[data-x]")) { closeModal(m); updModal = null; }
    });
    document.body.appendChild(m);
  }
  setTimeout(() => { if (S.online !== false && S.update && S.update.phase === "idle") { FM.checkUpdate(); setTimeout(poll, 1500); } }, 2500);

  $("#upd-check").addEventListener("click", () => {
    if (!S.online) { toast("internet yok", true); return; }
    FM.checkUpdate(); setTimeout(poll, 150);
  });
  $("#upd-install").addEventListener("click", () => {
    if (S.update && S.update.phase === "ready") { toast("yeniden başlatılıyor…"); FM.restartApp(); return; }
    FM.installUpdate(); setTimeout(poll, 150);
  });

  // --- animasyon ayarları ------------------------------------------------------------------------

  function renderAnim() {
    $("#anim-list").innerHTML = ANIMS.map((x) => {
      const c = anim[x.k];
      return '<div class="an-row' + (c.on ? "" : " is-off") + '" data-an="' + x.k + '">' +
        '<div class="head"><div class="n">' + x.n + '</div><span class="val">' + (c.on ? Number(c.speed).toFixed(2).replace(/0$/, "") + "×" : "kapalı") + "</span>" +
        '<button class="switch" type="button" role="switch" aria-checked="' + c.on + '"></button></div>' +
        '<div class="d">' + x.d + " · " + (c.on ? ams(x.k) + " ms" : "anında") + "</div>" +
        '<input type="range" min="0.25" max="3" step="0.25" value="' + c.speed + '" aria-label="hız" />' +
        '<div class="row-btns demo"><button class="btn btn-ghost" type="button" data-demo>DENE ▶</button></div></div>';
    }).join("");
  }
  $("#anim-list").addEventListener("click", (e) => {
    const row = e.target.closest("[data-an]");
    if (!row) return;
    const k = row.dataset.an;
    if (e.target.closest(".switch")) { anim[k].on = !anim[k].on; applyAnim(); renderAnim(); return; }
    if (e.target.closest("[data-demo]")) {
      if (k === "menu") menu({ title: "ÖRNEK MENÜ", sub: "hız: " + anim.menu.speed + "×", items: [{ g: "✓", t: "Tamam", fn: () => {} }] });
      else if (k === "modal") confirmDo("Bu bir örnek pencere.", () => {});
      else if (k === "toast") toast("örnek bildirim");
      else if (k === "over") { showSetMenu(true); setTimeout(() => openSub("anim"), Math.max(80, ams("over"))); }
      else if (k === "tab") { closeSettings(); go(tab === "home" ? "lib" : "home"); }
    }
  });
  $("#anim-list").addEventListener("input", (e) => {
    const row = e.target.closest("[data-an]");
    if (!row || e.target.type !== "range") return;
    anim[row.dataset.an].speed = Number(e.target.value);
    applyAnim();
    const c = anim[row.dataset.an];
    $(".val", row).textContent = c.on ? c.speed.toFixed(2).replace(/0$/, "") + "×" : "kapalı";
    $(".d", row).textContent = ANIMS.find((x) => x.k === row.dataset.an).d + " · " + (c.on ? ams(row.dataset.an) + " ms" : "anında");
  });
  $("#anim-reset").addEventListener("click", () => { anim = animDefaults(); applyAnim(); renderAnim(); toast("animasyonlar varsayılana döndü"); });

  // --- olaylar ---------------------------------------------------------------------------------------

  let lastLog = 0;
  function pollLogs() {
    const lines = J(FM.logs(lastLog), []);
    const term = $("#term");
    if (!lines.length) {
      if (!term.children.length) term.innerHTML = '<div class="empty">olay yok</div>';
      return;
    }
    const empty = $(".empty", term);
    if (empty) empty.remove();
    for (const l of lines) {
      lastLog = l.id;
      const d = new Date(l.t);
      const div = document.createElement("div");
      div.className = "ln";
      div.innerHTML = '<span class="t">' + pad(d.getHours()) + ":" + pad(d.getMinutes()) + ":" + pad(d.getSeconds()) + '</span> <span class="g ' + esc(l.tag) + '">' + esc(l.tag) + "</span> " + esc(l.msg);
      term.prepend(div);
    }
    while (term.children.length > 40) term.lastChild.remove();
  }
  $("#log-clear").addEventListener("click", () => { FM.clearLogs(); $("#term").innerHTML = ""; lastLog = 0; pollLogs(); });

  // --- bağlantı göstergesi ----------------------------------------------------------------------------

  let wasOnline = null;
  function renderConn() {
    const c = $("#conn");
    c.hidden = !!S.online && !S.dlActive;
    c.className = "conn " + (S.online ? "is-ok" : "is-off");
    $("span", c).textContent = S.online ? "↓" + S.dlActive : (S.dlActive ? "↓" + S.dlActive + " · " : "") + "ÇEVRİMDIŞI";
    if (wasOnline !== null && wasOnline !== S.online) {
      toast(S.online ? "internet geldi" : "çevrimdışı — indirilenler çalmaya devam eder");
      renderQueue();
      if (tab === "lib") renderLib();
      renderSearchState();
      if (S.online) loadHome(false);
      if (tab === "home") renderHome();
    }
    wasOnline = S.online;
  }

  // --- öneriler ----------------------------------------------------------------------------------

  /** Birkaç tohum şarkının "benzer şarkılar"ını karıştırıp birleştir; zaten olanları çıkar. */
  /** Aynı şarkının farklı yüklemeleri için anahtar: ad + ilk sanatçı (parantezler, "official video" vb. hariç). */
  function songKey(s) {
    const n = (x) => norm(x).replace(/\(.*?\)|\[.*?\]/g, " ")
      .replace(/\b(official|video|audio|lyrics?|music|hd|4k|klip|sozleri)\b/g, " ")
      .replace(/[^\p{L}\p{N}]+/gu, " ").trim();
    return n(s.title) + "|" + n(String(s.artist || "").split(/,| & | ve | feat| ft\./i)[0]);
  }
  function suggest(seeds, exclude, max, avoid) {
    const ids = seeds.filter((s) => s && String(s.id || "").startsWith("yt:")).slice(0, 3);
    if (!ids.length) return Promise.resolve([]);
    return Promise.all(ids.map((s) => call("similar", s.id.slice(3)).then((d) => d.songs || []).catch(() => [])))
      .then((lists) => {
        const out = [], seen = new Set(exclude);
        const keys = new Set((avoid || []).map(songKey));
        for (let i = 0; out.length < max && lists.some((l) => i < l.length); i++) {
          for (const l of lists) {
            const x = l[i];
            if (!x || seen.has(x.id)) continue;
            const k = songKey(x);
            if (keys.has(k)) continue;
            seen.add(x.id); keys.add(k);
            out.push(Object.assign({ kind: "song" }, x));
          }
        }
        return out.slice(0, max);
      });
  }

  // Sıranın altında: çalma servisinin öneri listesi (sıraya girenler de buradan).
  // Kendiliğinden yenilenmez: sadece yeni şarkı başlatınca ya da ↻ ile.
  let qs = { items: [], rev: -1 };
  function qsTick() {
    const on = prefs.radio === "true";
    $("#qs-panel").hidden = !on;
    if (!on || S.srev === qs.rev) return;
    qs.rev = S.srev;
    qs.items = J(FM.suggestions(), []);
    const c = J(FM.suggestChips ? FM.suggestChips() : "{}", {});
    qs.chips = c.chips || [];
    qs.sel = c.sel == null ? -1 : c.sel;
    renderQs();
  }
  function renderQsChips() {
    const el = $("#qs-chips");
    if (!qs.chips || !qs.chips.length) { setHtml(el, ""); return; }
    // YouTube'un ilk düğmesi genelde "Hepsi"; seçili değilse o basılı görünsün.
    setHtml(el, qs.chips.map((c, i) =>
      '<button type="button" data-chip-i="' + i + '" aria-pressed="' + (qs.sel === i || (qs.sel < 0 && i === 0 && c.sel)) + '">' + esc(c.title) + "</button>").join(""));
  }
  $("#qs-chips").addEventListener("click", (e) => {
    const b = e.target.closest("[data-chip-i]");
    if (!b) return;
    if (!S.online) { toast("internet yok", true); return; }
    const i = Number(b.dataset.chipI);
    const sel = qs.sel === i || (i === 0 && qs.chips[0] && qs.chips[0].sel && qs.sel < 0) ? -1 : i;
    qs.sel = sel;
    qs.items = [];
    renderQs();
    spinner($("#qs-spin"), true);
    setTimeout(() => spinner($("#qs-spin"), false), 2500);
    FM.setSuggestChip(sel);
  });

  function renderQs() {
    renderQsChips();
    const have = new Set(queue.map((q) => q.id));
    qs.items = qs.items.filter((x) => !have.has(x.id));
    $("#qs-list").innerHTML = qs.items.length ? qs.items.map((s, k) => songRow(s, k, { remote: !s.dl })).join("")
      : '<div class="empty-box">' + (S.online ? "öneri yok" : "internet yok") + "</div>";
  }
  bindSongList($("#qs-list"), () => qs.items, () => ({
    kind: "qsugg",
    onAdd: (it) => {
      enqueue([it], "end");
      qs.items = qs.items.filter((x) => x.id !== it.id);
      renderQs();
    },
  }));
  $("#qs-refresh").addEventListener("click", () => {
    if (!S.online) { toast("internet yok", true); return; }
    qs.items = [];
    renderQs();
    spinner($("#qs-spin"), true);
    setTimeout(() => spinner($("#qs-spin"), false), 2500);
    FM.refreshSuggestions();
  });

  // --- Windows medya denetimleri -----------------------------------------------------------------------
  // Ses mpv'de çalıyor, pencerede değil; bu yüzden klavyedeki medya tuşları ve Windows'un medya
  // göstergesi uygulamayı görmüyordu. Pencerede duyulmayan bir ses döndürülür ki tarayıcı çekirdeği
  // sisteme bir medya oturumu açsın; başlık, kapak ve tuşlar Media Session ile çekirdeğe bağlanır.
  // (Linux'ta bunu pencere başlatıcı MPRIS ile yapıyor.) Pencere window.FM_MEDIA'yı kendisi koyar.
  const media = { audio: null, id: null };

  function silentWav(secs) {
    const rate = 8000, n = rate * secs, b = new Uint8Array(44 + n), v = new DataView(b.buffer);
    const str = (o, t) => { for (let i = 0; i < t.length; i++) b[o + i] = t.charCodeAt(i); };
    str(0, "RIFF"); v.setUint32(4, 36 + n, true); str(8, "WAVEfmt ");
    v.setUint32(16, 16, true); v.setUint16(20, 1, true); v.setUint16(22, 1, true);
    v.setUint32(24, rate, true); v.setUint32(28, rate, true); v.setUint16(32, 1, true); v.setUint16(34, 8, true);
    str(36, "data"); v.setUint32(40, n, true);
    b.fill(128, 44);
    return URL.createObjectURL(new Blob([b], { type: "audio/wav" }));
  }

  function mediaTick() {
    const ms = navigator.mediaSession;
    if (!ms || !window.MediaMetadata) return;
    if (!media.audio) {
      media.audio = new Audio(silentWav(30));
      media.audio.loop = true;
      const on = (name, fn) => { try { ms.setActionHandler(name, fn); } catch (e) { /* bu eylem yok */ } };
      on("play", () => FM.play());
      on("pause", () => FM.pause());
      on("stop", () => FM.pause());
      on("nexttrack", () => FM.next());
      on("previoustrack", () => FM.prev());
      on("seekto", (d) => { if (d && d.seekTime != null) FM.seek(Math.round(d.seekTime * 1000)); });
    }
    const a = media.audio, cur = S.cur;
    const playing = !!cur && !!(S.playing || (S.want && S.state !== 4));
    if (!cur) {
      if (media.id !== null) { media.id = null; ms.metadata = null; }
    } else if (cur.id !== media.id) {
      media.id = cur.id;
      ms.metadata = new MediaMetadata({
        title: cur.title || "", artist: cur.artist || "",
        artwork: [{ src: new URL(ART + encodeURIComponent(cur.id), location.href).href, sizes: "512x512", type: "image/jpeg" }],
      });
    }
    if (playing && a.paused) a.play().catch(() => {});
    if (!playing && !a.paused) a.pause();
    ms.playbackState = !cur ? "none" : playing ? "playing" : "paused";
    const dur = (S.dur || 0) / 1000;
    if (cur && dur > 0 && ms.setPositionState) {
      try { ms.setPositionState({ duration: dur, position: Math.min(Math.max(0, (S.pos || 0) / 1000), dur), playbackRate: 1 }); } catch (e) { /* geçersiz konum */ }
    }
  }

  // --- döngü ------------------------------------------------------------------------------------------

  let ticks = 0;

  function poll() {
    const s = J(FM.state(), null);
    if (!s) return;
    S = s;
    if (window.FM_MEDIA) mediaTick();
    const libChanged = s.lrev !== lrev;
    if (libChanged || s.pyrev !== pyrev) {
      // pyrev: sadece çalma sayıları değişti → veriyi tazele, sayfaları baştan çizme.
      lrev = s.lrev;
      pyrev = s.pyrev;
      lib = J(FM.library(), []);
      if (libChanged) renderSideLists();
    }
    if (s.qrev !== qrev || libChanged) {
      qrev = s.qrev;
      queue = J(FM.queue(), []);
      renderQueue();
      if (prefs.radio === "true" && qs.items.length) renderQs();
    } else {
      markQueue();
    }
    if (s.arev !== arev) {
      const was = acct.loggedIn;
      arev = s.arev;
      acct = J(FM.account(), acct);
      renderAccount();
      if (tab === "lib") renderLib();
      if (!was && acct.loggedIn) { toast("◉ giriş yapıldı — kitaplık eşitleniyor"); syncAccount(); loadHome(true); }
    } else if (settingsOpen && acct.loggedIn) {
      renderAccount();
    }
    if (HAS_SC && s.screv !== screv) {
      screv = s.screv;
      sc = J(FM.scAccount(), sc);
      renderSc();
      if (tab === "lib") renderLib();
    } else if (HAS_SC && settingsOpen && sc.loggedIn) {
      renderSc();
    }
    syncTick();
    renderConn();
    renderNow();
    renderMini();
    renderUpdate();
    updatePrompt();
    if (libChanged) {
      if (tab === "home") renderHome();
      if (tab === "lib") renderLib();
      if (sh) reloadSheet();
      if (tab === "search" && sResults.length) renderSearch();
      if (settingsOpen) renderStats();
    }
    if (settingsOpen) {
      if (s.drev !== drev || s.dlActive) { drev = s.drev; renderDownloads(); }
      if (ticks % 4 === 0) pollLogs();
    }
    if (ticks % 20 === 0) loadHome(false);
    qsTick();
    ticks++;
  }

  // === MASAÜSTÜ ==========================================================================================
  // Mod anahtarı (YT Music / SoundCloud), üst çubuk, sol menü, kart okları, akış, alt çalar çubuğu ve
  // SoundCloud: parça sayfası, kitaplık, profil, akış. Telefonda da (SC destekleyen köprüyle) çalışır.

  const fmtK = (n) => {
    n = Number(n) || 0;
    if (n >= 1e6) return (n / 1e6).toFixed(n >= 1e7 ? 0 : 1).replace(".", ",") + " Mn";
    if (n >= 1e4) return Math.round(n / 1e3) + " B";
    if (n >= 1e3) return (n / 1e3).toFixed(1).replace(".", ",") + " B";
    return String(n);
  };
  function ago(iso) {
    const t = Date.parse(iso || "");
    if (!t) return "";
    const d = (Date.now() - t) / 1000;
    if (d < 3600) return Math.max(1, Math.round(d / 60)) + " dk önce";
    if (d < 86400) return Math.round(d / 3600) + " saat önce";
    if (d < 86400 * 30) return Math.round(d / 86400) + " gün önce";
    if (d < 86400 * 365) return Math.round(d / (86400 * 30)) + " ay önce";
    return Math.round(d / (86400 * 365)) + " yıl önce";
  }

  function setMode(m) {
    if (!HAS_SC || m === MODE) return;
    MODE = m;
    document.documentElement.dataset.mode = m;
    applyUi();
    FM.setPref("mode", m);
    layoutChrome();
    prefs.mode = m;
    renderModeUi();
    closePlayer(true); closeSettings(); closeSheetAll();
    if (m === "yt" && tab === "feed") go("home");
    // Aramayı yeni moda göre tekrarla.
    sResults = []; sAll = null; sLastQ = ""; renderSearch();
    if (tab === "search" && $("#s-q").value.trim()) doSearch();
    loadHome(false);
    if (tab === "home") renderHome();
    if (tab === "lib") renderLib();
    toast(m === "sc" ? "SoundCloud modu" : "YouTube Music modu");
  }

  function renderModeUi() {
    if (!HAS_SC) return;
    $$("#modesw [data-mode]").forEach((b) => b.setAttribute("aria-selected", String(b.dataset.mode === MODE)));
    const sc_ = MODE === "sc";
    $("#s-q").placeholder = sc_ ? "SoundCloud'da ara" : "Şarkı, albüm, sanatçı ara ya da link yapıştır";
    const lbl = sc_ ? { all: "HEPSİ", songs: "PARÇALAR", artists: "KİŞİLER", albums: "ALBÜMLER", playlists: "LİSTELER" }
      : { all: "TÜMÜ", songs: "ŞARKILAR", videos: "VİDEOLAR", albums: "ALBÜMLER", artists: "SANATÇILAR", playlists: "LİSTELER" };
    $$("#s-filter button").forEach((b) => { if (lbl[b.dataset.f]) b.textContent = lbl[b.dataset.f]; });
    $$("#s-filter button").forEach((b) => b.setAttribute("aria-pressed", String(b.dataset.f === sFilter)));
    // SoundCloud'da "HEPSİ" (telefonda da) varsayılan; YouTube'da telefonda "TÜMÜ" yok.
    if (sc_ && (sFilter === "videos" || (!DESKTOP && sFilter === "songs" && !sLastQ))) $('#s-filter [data-f="all"]').click();
    else if (!sc_ && !DESKTOP && sFilter === "all") $('#s-filter [data-f="songs"]').click();
    renderSideLists();
  }

  /** Liste kaynağı etiketi: YT / SC (kendi listelerinde yok). */
  function srcTag(p) {
    return p.sc ? '<span class="side-tag sc">SC</span>' : p.yt ? '<span class="side-tag yt">YT</span>' : "";
  }
  /** Listeleri önce YouTube (ve kendi listelerin), sonra SoundCloud olarak iki gruba ayırır. */
  function splitLists(pls) {
    return [pls.filter((p) => !p.sc), pls.filter((p) => p.sc)];
  }

  /** Sol menüdeki listeler: tam ad + sağda kaynak etiketi; YT grubu, çizgi, SC grubu. */
  function renderSideLists() {
    if (!DESKTOP) return;
    const el = $("#side-lists");
    const cur = sh && sh.kind === "pl" ? sh.id : null;
    const row = (p) => '<button type="button" class="side-pl' + (p.id === cur ? " is-on" : "") + '" data-pl="' + esc(p.id) + '" title="' +
      esc(p.name) + " · " + p.count + ' şarkı"><b>' + esc(p.name) + "</b>" + srcTag(p) + "</button>";
    const [yt, scl] = splitLists(J(FM.playlists(), []));
    setHtml(el, yt.map(row).join("") + (yt.length && scl.length ? '<div class="side-sep"></div>' : "") + scl.map(row).join("") ||
      '<p class="muted mono side-empty">henüz liste yok</p>');
  }

  // --- masaüstü SoundCloud kitaplığı (soundcloud.com/you/library gibi) ---

  let scLib = null, scLibAt = 0, scLibTab = "overview", scLibItems = [], scLibBusy = false;
  const SCLIB_TABS = { recent: "Son çalınanlar", likes: "Beğeniler", playlists: "Listeler", albums: "Albümler", following: "Takip edilenler", history: "Geçmiş" };

  /** Kare / yuvarlak kart: parça, liste ya da kişi. */
  function scTile(it, q, likeMark) {
    const user = it.kind === "artist";
    const sub = user ? '<span class="scl-fol">♟ ' + fmtK(it.subs) + " takipçi</span>" : esc(it.kind === "song" ? it.user || it.artist || "" : it.artist || "");
    const cur = it.kind === "song" && S.cur && S.cur.id === it.id ? " is-cur" : "";
    return '<div class="scl-card' + (user ? " is-user" : "") + cur + '" data-q="' + q + '"' + (it.kind === "song" ? ' data-id="' + esc(it.id) + '"' : "") + ">" +
      '<div class="art' + (user ? " round" : "") + '">' + (it.thumb ? '<img loading="lazy" decoding="async" src="' + esc(it.thumb) + '" onerror="this.remove()" alt="">' : "") +
      (it.kind !== "artist" ? '<span class="scl-play">▶</span>' : "") + "</div>" +
      '<div class="nm">' + (likeMark && it.kind === "song" ? '<span class="scl-heart">♥</span>' : "") + esc(it.title) + "</div>" +
      '<div class="ar">' + sub + "</div></div>";
  }

  function renderScLib() {
    $$("#sclib-tabs button").forEach((b) => b.setAttribute("aria-selected", String(b.dataset.t === scLibTab)));
    const body = $("#sclib-body");
    if (!sc.loggedIn) {
      body.innerHTML = '<div class="sclib-login"><p>Beğendiğin parçalar, listelerin ve takip ettiklerin burada görünsün.</p>' +
        '<button class="btn btn-solid" type="button" id="sclib-login">SoundCloud\'a giriş yap</button></div>';
      $("#sclib-login").addEventListener("click", () => { openSettings(); openSub("acct"); });
      return;
    }
    if (!scLib || Date.now() - scLibAt > 120000) loadScLib();
    if (!scLib) { if (!body.firstChild) body.innerHTML = '<div class="empty-box">yükleniyor…</div>'; return; }
    scLibItems = [];
    const put = (it) => scLibItems.push(it) - 1;
    const grid = (arr, like, n) => '<div class="scl-grid">' + (n ? arr.slice(0, n) : arr).map((it) => scTile(it, put(it), like)).join("") + "</div>";
    const sec = (key, arr, like, n) => !arr.length ? "" :
      '<section class="scl-sec"><div class="scl-head"><h3>' + SCLIB_TABS[key] + "</h3>" +
      (key !== "recent" && arr.length > n ? '<button type="button" class="scl-all" data-t="' + key + '">Hepsini gör</button>' : "") + "</div>" + grid(arr, like, n) + "</section>";
    let html = "";
    const d = scLib;
    if (scLibTab === "overview") {
      html = sec("recent", d.recent, false, 6) + sec("likes", d.likes, true, 12) + sec("playlists", d.playlists, false, 6) +
        sec("albums", d.albums, false, 6) + sec("following", d.following, false, 6);
      if (!html) html = '<div class="empty-box">kitaplığın boş</div>';
    } else if (scLibTab === "history") {
      html = d.history.length ? '<div class="scl-hist">' + d.history.map((it) => scCard(it, put(it)).replace('data-k="', 'data-q="')).join("") + "</div>"
        : '<div class="empty-box">geçmiş boş</div>';
    } else {
      const arr = d[scLibTab] || [];
      html = arr.length ? '<div class="scl-head"><h3>' + SCLIB_TABS[scLibTab] + '</h3><span class="muted mono">' + arr.length + "</span></div>" + grid(arr, scLibTab === "likes")
        : '<div class="empty-box">burada bir şey yok</div>';
    }
    body.innerHTML = html;
    loadWaves(body);
  }

  function loadScLib() {
    if (scLibBusy || !S.online) return;
    scLibBusy = true;
    call("scLibrary").then((d) => {
      scLib = d; scLibAt = Date.now();
    }).catch((e) => {
      if (!scLib) $("#sclib-body").innerHTML = '<div class="empty-box">yüklenemedi: ' + esc(e.message) + "</div>";
    }).finally(() => {
      scLibBusy = false;
      if (scLib && tab === "lib" && MODE === "sc") renderScLib();
    });
  }

  if (HAS_SC) {
    const toTab = (t) => { scLibTab = t; renderScLib(); $('[data-view="lib"] .page').scrollTo({ top: 0 }); };
    $("#sclib-tabs").addEventListener("click", (e) => {
      const b = e.target.closest("[data-t]");
      if (b) toTab(b.dataset.t);
    });
    $("#sclib-body").addEventListener("click", (e) => {
      const b = e.target.closest(".scl-all");
      if (!b) return;
      e.stopPropagation();
      toTab(b.dataset.t);
    }, true);
    bindSongList($("#sclib-body"), () => scLibItems, () => ({ kind: "sclib" }), ".scl-card, .scs-tr", "q");
  }

  // --- masaüstü arama sayfaları ---

  /** YT: üstte büyük sonuç kartı + şarkıları, altında diğer sonuçlar. SC: kişi kartı + dalga formlu parça kartları. */
  function renderSearchDesk(el) {
    const byId = new Map(lib.map((x) => [x.id, x]));
    const withLib = (r) => { const k = byId.get(r.id); return k ? Object.assign({}, r, { dl: k.dl, liked: k.liked }) : r; };
    const total = MODE === "sc" && sAll ? sAll.total : 0;
    $("#s-sec").innerHTML = sLastQ ? "<b>&gt;</b> “" + esc(sLastQ) + "” · " + (total ? fmtK(total) + " sonuç" : sResults.length + " sonuç") : "";
    if (!sResults.length) { setHtml(el, sLastQ ? '<div class="empty-box">sonuç yok</div>' : ""); return; }
    let html = "";
    if (MODE === "sc") {
      html = sResults.map((r, k) => {
        if (r.kind === "artist") {
          return '<div class="scs-user" data-k="' + k + '"><div class="art round">' + (r.thumb ? '<img loading="lazy" decoding="async" src="' + esc(r.thumb) + '" onerror="this.remove()" alt="">' : "") + "</div>" +
            '<div class="t"><div class="nm">' + esc(r.title) + (r.verified ? ' <span class="vf">✓</span>' : "") + "</div>" +
            '<div class="ar mono">♟ ' + fmtK(r.subs) + " takipçi" + (r.tracks ? " · " + fmtK(r.tracks) + " parça" : "") + (r.city ? " · " + esc(r.city) : "") + "</div></div>" +
            '<span class="btn">PROFİL →</span></div>';
        }
        if (r.kind === "list") {
          return '<div class="row pl-row scs-list" data-k="' + k + '">' + artHtml(r, true) +
            '<div class="t"><div class="nm">' + esc(r.title) + '</div><div class="ar">' + (r.album ? "albüm · " : "liste · ") + esc(r.artist || "") +
            (r.count > 0 ? " · " + r.count + " parça" : "") + (r.likes ? " · ♥ " + fmtK(r.likes) : "") + "</div></div>" +
            '<span class="more">→</span></div>';
        }
        return scCard(withLib(r), k);
      }).join("");
      setHtml(el, '<div class="scs">' + html + "</div>");
      loadWaves(el);
      return;
    }
    // YouTube Music
    const top = sAll && sAll.top;
    let k0 = 0;
    if (top) {
      const round = top.kind === "artist";
      const songs = top.songs || [];
      html += '<div class="yts-top"><div class="yts-card" data-top="1">' +
        '<div class="art' + (round ? " round" : "") + '">' + (top.thumb ? '<img src="' + esc(top.thumb) + '" onerror="this.remove()" alt="">' : "") + "</div>" +
        '<div class="t"><div class="nm">' + esc(top.title) + '</div><div class="ar">' + esc(top.sub || "") + "</div>" +
        '<div class="yts-btns">' + (top.shuffle ? '<button class="btn btn-solid" type="button" data-topact="shuffle">⤮ KARIŞTIR</button>' : "") +
        (top.radio ? '<button class="btn" type="button" data-topact="radio">◉ MIX</button>' : "") +
        (top.kind === "song" ? '<button class="btn btn-solid" type="button" data-topact="play">▶ ÇAL</button>' : "") + "</div></div></div>" +
        (songs.length ? '<div class="yts-songs">' + songs.map((x, i) => songRow(withLib(x), 1 + i, { remote: true, sub: x.sub })).join("") + "</div>" : "") +
        "</div>";
      k0 = 1 + songs.length;
    }
    const rest = sResults.slice(k0);
    if (rest.length) {
      html += '<h3 class="yts-h">' + (top ? "Diğer sonuçlar" : "Sonuçlar") + "</h3>" + rest.map((r, i) => {
        const k = k0 + i;
        if (r.kind === "song" || !r.kind) return songRow(withLib(r), k, { remote: true, sub: r.sub });
        return '<div class="row pl-row' + (r.kind === "artist" ? " is-artist" : "") + '" data-k="' + k + '">' + artHtml(r, true) +
          '<div class="t"><div class="nm">' + esc(r.title) + '</div><div class="ar">' + esc(r.sub || r.artist || "") + "</div></div>" +
          '<span class="more">→</span></div>';
      }).join("");
    }
    setHtml(el, html);
  }

  /** SoundCloud parça kartı (arama sonuçları): kapak, ▶, ad, dalga formu, sayılar. */
  function scCard(r, k) {
    const cur = S.cur && S.cur.id === r.id;
    return '<div class="scs-tr' + (cur ? " is-cur" : "") + '" data-k="' + k + '" data-id="' + esc(r.id) + '">' + artHtml(r, true) +
      '<div class="scs-body"><div class="scs-top">' +
      '<button class="scs-play" type="button" data-act="play" aria-label="çal">' + ico(cur && S.playing ? "pause" : "play") + "</button>" +
      '<div class="scs-who"><div class="ar">' + esc(r.user || r.artist || "") + '</div><div class="nm">' + esc(r.title) + "</div></div>" +
      '<div class="scs-when mono">' + esc(ago(r.created)) + (r.genre ? '<span class="scs-genre">#' + esc(r.genre) + "</span>" : "") + "</div></div>" +
      '<div class="scs-wave"><canvas data-wave="' + esc(r.waveform || "") + '"></canvas>' +
      '<span class="scs-dur mono">' + fmt(r.dur) + "</span></div>" +
      '<div class="scs-acts mono"><span class="scs-pill">♥ ' + fmtK(r.likes) + '</span><span class="scs-pill">⟲ ' + fmtK(r.reposts) + "</span>" +
      '<button class="add scs-pill" type="button" data-act="add" aria-label="sıraya ekle">＋</button>' +
      '<button class="more scs-pill" type="button" data-act="more" aria-label="menü">⋯</button>' +
      '<span class="scs-stat">▶ ' + fmtK(r.plays) + " · ✉ " + fmtK(r.comments) + "</span></div></div></div>";
  }

  const waveCache = new Map();
  function drawMini(cv, bars, frac) {
    const w = cv.clientWidth, h = cv.clientHeight;
    if (!w || !h) return;
    const dpr = window.devicePixelRatio || 1;
    cv.width = Math.round(w * dpr); cv.height = Math.round(h * dpr);
    const g = cv.getContext("2d");
    g.setTransform(dpr, 0, 0, dpr, 0, 0);
    const cs = getComputedStyle(document.documentElement);
    const played = cs.getPropertyValue("--red").trim() || "#f33";
    const rest = cs.getPropertyValue("--text-3").trim() || "#888";
    const n = Math.max(40, Math.floor(w / 3));
    const base = h * 0.7;
    for (let i = 0; i < n; i++) {
      const v = bars && bars.length ? Math.max(0.05, bars[Math.floor((i / n) * bars.length)]) : 0.08;
      const x = i * (w / n);
      g.fillStyle = i / n < frac ? played : rest;
      g.fillRect(x, base - v * base, 2, v * base);
      g.globalAlpha = 0.3;
      g.fillRect(x, base + 1, 2, v * (h - base - 1));
      g.globalAlpha = 1;
    }
  }
  /** Görünen kartların dalga formlarını çek (önbellekli) ve çiz. */
  function loadWaves(root) {
    $$("canvas[data-wave]", root).forEach((cv) => {
      const url = cv.dataset.wave;
      const card = cv.closest("[data-id]");
      const frac = () => (card && S.cur && S.cur.id === card.dataset.id && S.dur ? S.pos / S.dur : 0);
      if (!url) { drawMini(cv, null, frac()); return; }
      if (waveCache.has(url)) { drawMini(cv, waveCache.get(url), frac()); return; }
      drawMini(cv, null, 0);
      call("scWave", url).then((w) => { waveCache.set(url, w); if (cv.isConnected) drawMini(cv, w, frac()); }).catch(() => {});
    });
  }
  /** Çalan parçanın kartını güncel tut (konum + ▶/❚❚). */
  function tickSearchCards() {
    if (!HAS_SC || MODE !== "sc") return;
    $$(".view.is-active .scs-tr, #sheet:not([hidden]) .scs-tr").forEach((c) => {
      const lc = c.classList.contains("scp");
      const cur = lc ? !!(S.cur && (c._tracks || []).some((x) => x.id === S.cur.id)) : S.cur && S.cur.id === c.dataset.id;
      if (lc) $$(".scp-tr", c).forEach((r) => r.classList.toggle("is-cur", !!(S.cur && (c._tracks[r.dataset.i] || {}).id === S.cur.id)));
      c.classList.toggle("is-cur", !!cur);
      const b = $(".scs-play", c);
      if (b) setIco(b, cur && S.playing ? "pause" : "play");
      if (cur || c._wasCur) {
        const cv = $("canvas", c);
        if (cv) drawMini(cv, waveCache.get(cv.dataset.wave), cur && S.dur ? S.pos / S.dur : 0);
      }
      c._wasCur = !!cur;
    });
  }

  // YT üst sonuç kartı: karta dokun → aç; KARIŞTIR / MIX → çal.
  $("#s-list").addEventListener("click", (e) => {
    const card = e.target.closest(".yts-card");
    if (!card || !sAll || !sAll.top) return;
    e.stopPropagation();
    const top = sAll.top;
    const act = e.target.closest("[data-topact]")?.dataset.topact;
    if (act === "shuffle" || act === "radio") {
      const pl = act === "shuffle" ? top.shuffle : top.radio;
      toast(act === "shuffle" ? "⤮ karıştırılıyor…" : "◉ mix hazırlanıyor…");
      call("openYt", pl).then((d) => { if (d.songs && d.songs.length) enqueue(d.songs, act === "shuffle" ? "shuffle" : "replace"); else toast("boş", true); })
        .catch((er) => toast("açılamadı: " + er.message, true));
      return;
    }
    if (top.kind === "artist") openArtist(top.id, top.title, top.thumb);
    else if (top.kind === "list") openYtList(top.list, top.title, top.thumb);
    else if (top.kind === "song" && top.song) enqueue([top.song], "now");
  }, true);

  // --- telefon YT sanatçı sayfası (YT Music gibi): tam genişlik kapak, ad ve aylık dinleyici
  // kapağın üstünde; abone · MIX · ▶; en çok dinlenenler; albüm / tekli / video rafları ---
  function renderArtistMobile() {
    const hero = $("#sheet-hero");
    const songs = sh.songs || [];
    const img = sh.banner || sh.thumb;
    hero.className = "sheet-hero arm-hero" + (sh.banner ? " has-banner" : "");
    hero.innerHTML = '<div class="arm-top">' +
      (img ? '<div class="arm-bg" style="background-image:url(&quot;' + esc(img) + '&quot;)"></div>' : "") +
      '<div class="arm-info"><h1>' + esc(sh.name || "") + "</h1>" +
      (sh.monthly ? '<div class="arm-sub">' + esc(sh.monthly) + "</div>" : "") + "</div></div>" +
      '<div class="arm-acts">' + (sh.subs ? '<span class="arm-subs">ABONE<b>' + esc(sh.subs) + "</b></span>" : "") +
      '<div class="arm-right">' + (sh.radio ? '<button class="arm-ic" type="button" data-hero="radio" aria-label="mix">((•))</button>' : "") +
      (sh.shuffle || songs.length ? '<button class="arm-play" type="button" data-hero="shuffle" aria-label="çal">▶</button>' : "") +
      "</div></div>";
    $("#sheet-sec").innerHTML = "";
    $("#sheet-bar").hidden = true;
    let html = "";
    if (songs.length) {
      html += '<section class="arm-sec"><div class="arm-h"><h2>' + esc(sh.songsTitle || "En çok dinlenenler") + "</h2>" +
        '<button class="btn btn-ghost" type="button" data-arm="playall">HEPSİNİ ÇAL</button>' +
        (sh.allId ? '<button class="arm-more" type="button" data-hero-all="1" aria-label="tümü">›</button>' : "") + "</div>" +
        songs.map((x, k) => songRow(x, k, { remote: !x.dl })).join("") + "</section>";
    }
    let k = songs.length;
    (sh.shelves || []).forEach((sec) => {
      const cells = sec.items.map((it) => {
        const kk = k++;
        return '<button type="button" class="card' + (it.kind !== "song" ? " is-list" : "") + (it.kind === "artist" ? " is-artist" : "") +
          '" data-k="' + kk + '">' + itemArt(it) + '<div class="nm">' + esc(it.title) + '</div><div class="ar">' + esc(it.sub || it.artist || "") + "</div></button>";
      }).join("");
      html += '<section class="hs arm-shelf"><div class="hs-head"><div class="tt"><h2>' + esc(sec.title) + "</h2></div></div>" +
        '<div class="hscroll hs-cards' + (sec.wide ? " is-wide" : "") + '">' + cells + "</div></section>";
    });
    $("#sheet-list").innerHTML = html || '<div class="empty-box">şarkı bulunamadı</div>';
  }
  // Kapak geçince üst çubuk dolsun ve sanatçının adı görünsün (YT Music'teki gibi).
  $("#sheet-body").addEventListener("scroll", () => {
    const s = $("#sheet");
    const list = s.classList.contains("is-y2");
    if (!list && !s.classList.contains("is-artist-yt")) return;
    const top = list ? $("#sheet-hero") : $(".arm-top");
    const past = top ? $("#sheet-body").scrollTop > top.offsetHeight - 70 : false;
    if (past !== s.classList.contains("is-scrolled")) {
      s.classList.toggle("is-scrolled", past);
      $("#sheet-title").textContent = past ? (sh && sh.name) || "" : list ? "LİSTE" : "SANATÇI";
    }
  }, { passive: true });

  // --- masaüstü YT sanatçı sayfası: geniş kapak, en çok dinlenenler tablosu, raflar ---
  function renderArtistDesk() {
    const hero = $("#sheet-hero");
    const songs = sh.songs || [];
    const img = sh.banner || sh.thumb;
    hero.className = "sheet-hero art-hero" + (sh.banner ? " has-banner" : "");
    hero.innerHTML = (img ? '<div class="art-bg" style="background-image:url(&quot;' + esc(img) + '&quot;)"></div>' : "") +
      '<div class="art-info"><h1>' + esc(sh.name || "") + "</h1>" +
      (sh.monthly ? '<div class="art-sub mono">' + esc(sh.monthly) + "</div>" : "") +
      '<div class="art-btns">' + (sh.shuffle || songs.length ? '<button class="btn btn-solid" type="button" data-hero="shuffle">⤮ KARIŞTIR</button>' : "") +
      (sh.radio ? '<button class="btn" type="button" data-hero="radio">◉ MIX</button>' : "") +
      (sh.subs ? '<span class="art-subs mono">' + esc(sh.subs) + " abone</span>" : "") + "</div></div>";
    $("#sheet-sec").innerHTML = "";
    $("#sheet-bar").hidden = true;
    const el = $("#sheet-list");
    let html = "";
    if (songs.length) {
      html += '<section class="art-sec"><div class="art-h"><h2>' + esc(sh.songsTitle || "En çok dinlenen şarkılar") + "</h2>" +
        (sh.allId ? '<button class="hs-more" type="button" data-hero-all="1">Tümünü göster</button>' : "") + "</div>" +
        '<div class="art-table">' + songs.map((x, k) =>
          '<div class="row art-tr" data-k="' + k + '">' + artHtml(x, !x.dl) +
          '<div class="nm">' + esc(x.title) + '</div><div class="c mono">' + esc(x.artist || "") + '</div><div class="c mono">' + esc(x.views || "") +
          '</div><div class="c mono">' + esc(x.album || "") + "</div>" +
          '<button class="add" type="button" data-act="add" aria-label="sıraya ekle">＋</button>' +
          '<button class="more" type="button" data-act="more" aria-label="menü">⋯</button></div>').join("") + "</div></section>";
    }
    let k = songs.length;
    (sh.shelves || []).forEach((sec) => {
      const cells = sec.items.map((it) => {
        const kk = k++;
        return '<button type="button" class="card' + (it.kind !== "song" ? " is-list" : "") + (it.kind === "artist" ? " is-artist" : "") +
          '" data-k="' + kk + '">' + itemArt(it) + '<div class="nm">' + esc(it.title) + '</div><div class="ar">' + esc(it.sub || it.artist || "") + "</div></button>";
      }).join("");
      html += '<section class="hs art-shelf"><div class="hs-head"><div class="tt"><h2>' + esc(sec.title) + "</h2></div>" +
        '<div class="hs-nav"><button type="button" class="hs-more">Diğer</button><button type="button" class="hs-arrow" data-dir="-1">‹</button>' +
        '<button type="button" class="hs-arrow" data-dir="1">›</button></div></div>' +
        '<div class="hscroll hs-cards' + (sec.wide ? " is-wide" : "") + '">' + cells + "</div></section>";
    });
    setHtml(el, html || '<div class="empty-box">şarkı bulunamadı</div>');
  }

  // --- SoundCloud albüm / liste kartı (profildeki gibi: dalga formu + numaralı parçalar) ---

  const listCards = new Map();
  function scListCard(r, k) {
    return '<div class="scs-tr scp" data-k="' + k + '" data-lid="' + esc(r.url || r.list) + '">' + artHtml(r, true) +
      '<div class="scs-body"><div class="scs-top">' +
      '<button class="scs-play" type="button" data-scp="play" aria-label="çal">' + ico("play") + "</button>" +
      '<div class="scs-who"><div class="ar">' + esc(r.artist || "") + '</div><div class="nm">' + esc(r.title) +
      ' <span class="scp-kind">' + (r.album ? "Albüm" : "Liste") + '<i class="scp-year"></i></span></div></div>' +
      '<div class="scs-when mono scp-when"></div></div>' +
      '<div class="scs-wave"><canvas></canvas><span class="scs-dur mono"></span></div>' +
      '<div class="scp-list"><div class="muted mono scp-wait">parçalar yükleniyor…</div></div>' +
      '<div class="scs-acts mono"><span class="scs-pill">♥ ' + fmtK(r.likes) + '</span><span class="scs-pill scp-rep">⟲ –</span>' +
      '<button class="scs-pill" type="button" data-scp="add" aria-label="hepsini sıraya ekle">＋</button>' +
      '<span class="scs-stat">' + (r.count ? r.count + " parça" : "") + "</span></div></div></div>";
  }
  function fillListCard(card, d) {
    const tr = d.tracks || [];
    card._tracks = tr;
    $(".scp-year", card).textContent = d.year ? " · " + d.year : "";
    $(".scp-when", card).innerHTML = esc(ago(d.created)) + (d.genre ? '<span class="scs-genre">#' + esc(d.genre) + "</span>" : "");
    $(".scp-rep", card).textContent = "⟲ " + fmtK(d.reposts);
    const first = tr[0];
    const cv = $(".scs-wave canvas", card);
    if (first) { card.dataset.id = first.id; cv.dataset.wave = first.waveform || ""; $(".scs-dur", card).textContent = fmt(first.dur); }
    const open = card.classList.contains("is-open");
    const cur = S.cur && S.cur.id;
    $(".scp-list", card).innerHTML = tr.length ? '<div class="scp-rows">' + tr.map((x, i) =>
      '<div class="scp-tr' + (x.id === cur ? " is-cur" : "") + '" data-scp="track" data-i="' + i + '"><div class="art">' +
      (x.thumb ? '<img loading="lazy" decoding="async" src="' + esc(x.thumb) + '" onerror="this.remove()" alt="">' : "") + "</div>" +
      '<span class="scp-n mono">' + (i + 1) + ' ·</span><span class="scp-t">' + esc(x.title) + "</span>" +
      '<span class="scp-pl mono">▶ ' + fmtK(x.plays) + "</span></div>").join("") + "</div>" +
      (tr.length > 5 ? '<button type="button" class="scp-more" data-scp="toggle">' + (open ? "Daha az göster" : tr.length + " parçayı gör") + "</button>" : "")
      : '<div class="muted mono scp-wait">parça yok</div>';
    loadWaves(card);
  }
  /** Görünen liste kartlarının parçalarını getir (önbellekli). */
  function loadListCards(root) {
    $$(".scp", root).forEach((card) => {
      const id = card.dataset.lid;
      if (listCards.has(id)) { fillListCard(card, listCards.get(id)); return; }
      call("scListCard", id).then((d) => {
        listCards.set(id, d);
        $$('.scp[data-lid="' + CSS.escape(id) + '"]').forEach((c) => fillListCard(c, d));
      }).catch(() => { const w = $(".scp-wait", card); if (w) w.textContent = "parçalar alınamadı"; });
    });
  }
  if (HAS_SC) {
    // Kart içi: ▶ hepsini çal, parçaya dokun → listeyi oradan çal, ＋ sıraya, aç/kapa.
    document.addEventListener("click", (e) => {
      const b = e.target.closest("[data-scp]");
      if (!b) return;
      const card = b.closest(".scp");
      if (!card) return;
      e.stopPropagation();
      const tr = card._tracks || [];
      const act = b.dataset.scp;
      if (act === "toggle") { card.classList.toggle("is-open"); b.textContent = card.classList.contains("is-open") ? "Daha az göster" : tr.length + " parçayı gör"; return; }
      if (!tr.length) { toast("parçalar yükleniyor…"); return; }
      if (act === "play") { if (card.classList.contains("is-cur")) { FM.toggle(); setTimeout(poll, 100); } else enqueue(tr, "replace", 0); }
      else if (act === "add") enqueue(tr, "end");
      else if (act === "track") enqueue(tr, "replace", Number(b.dataset.i));
    }, true);
  }

  // --- masaüstü SoundCloud sanatçı sayfası (soundcloud.com/<kişi> gibi) ---

  const SCA_TABS = [["all", "Hepsi"], ["popular", "Popüler parçalar"], ["recent", "Parçalar"], ["albums", "Albümler"], ["playlists", "Listeler"], ["reposts", "Repostlar"]];

  function renderScArtistDesk() {
    const a = sh.sca;
    const hero = $("#sheet-hero");
    hero.className = "sheet-hero sca-hero" + (a.banner ? " has-banner" : "");
    hero.innerHTML = '<div class="sca-bg"' + (a.banner ? ' style="background-image:url(&quot;' + esc(a.banner) + '&quot;)"' : "") + "></div>" +
      '<div class="sca-who"><div class="art round sca-av">' + (a.avatar ? '<img src="' + esc(a.avatar) + '" onerror="this.remove()" alt="">' : "") + "</div>" +
      '<div class="sca-names"><h1><span>' + esc(a.name) + "</span>" + (a.verified ? '<i class="sca-vf" title="doğrulanmış">✓</i>' : "") + "</h1>" +
      (a.full && a.full !== a.name ? '<div class="sca-sub">' + esc(a.full) + "</div>" : "") +
      (a.city ? '<div class="sca-sub">' + esc(a.city) + "</div>" : "") +
      (a.pro ? '<div class="sca-pro mono">ARTIST PRO</div>' : "") + "</div></div>";
    $("#sheet-sec").innerHTML = "";
    $("#sheet-bar").hidden = true;

    const items = [];
    const put = (it) => items.push(it) - 1;
    const cards = (arr, n) => (n ? arr.slice(0, n) : arr).map((it) => (it.kind === "song" ? scCard(it, put(it)) : scListCard(it, put(it)))).join("");
    const grid = (arr, n) => '<div class="scl-grid">' + (n ? arr.slice(0, n) : arr).map((it) => scTile(it, put(it)).replace('data-q="', 'data-k="')).join("") + "</div>";
    const head = (t, key, more) => '<div class="sca-h"><h2>' + t + "</h2>" + (more ? '<button type="button" class="sca-more" data-sca-tab="' + key + '">Hepsini gör</button>' : "") + "</div>";
    const t = sh.scaTab || "all";
    let main = "";
    if (t === "all") {
      if (a.recent.length) main += head("Son paylaşılanlar", "recent", a.recent.length > 3) + cards(a.recent, 3);
      if (a.popular.length) main += head("Popüler parçalar", "popular", a.popular.length > 3) + cards(a.popular, 3);
      if (a.albums.length) main += head("Albümler", "albums", a.albums.length > 2) + cards(a.albums, 2);
      if (a.playlists.length) main += head("Listeler", "playlists", a.playlists.length > 2) + cards(a.playlists, 2);
      if (a.reposts.length) main += head("Repostlar", "reposts", a.reposts.length > 3) + cards(a.reposts, 3);
    } else if (a[t].length) main = cards(a[t]);
    if (!main) main = '<div class="empty-box">burada bir şey yok</div>';
    if (t !== "all" && a.next && a.next[t]) main += '<div class="sca-loading mono muted">' + (sh.scaBusy ? "yükleniyor…" : "↓ kaydırdıkça devamı gelir") + "</div>";

    // Sağ sütun: sayılar, benzer sanatçılar (üçer üçer, YENİLE ile sıradakiler), takipçiler.
    const rel = a.related || [];
    const off = rel.length ? (sh.scaRel || 0) % rel.length : 0;
    const relShown = rel.slice(off, off + 3).concat(off + 3 > rel.length ? rel.slice(0, Math.max(0, Math.min(3, rel.length) - (rel.length - off))) : []);
    const side = '<aside class="sca-side">' +
      '<div class="sca-stats"><div><span>Takipçi</span><b>' + fmtK(a.followers) + '</b></div><div><span>Takip</span><b>' + fmtK(a.followings) +
      '</b></div><div><span>Parça</span><b>' + fmtK(a.tracks) + "</b></div></div>" +
      (a.desc ? '<p class="sca-desc">' + esc(a.desc) + "</p>" : "") +
      (relShown.length ? '<div class="sca-sh mono"><span>♟ BENZER SANATÇILAR</span>' +
        (rel.length > 3 ? '<button type="button" class="sca-refresh" data-sca="refresh">↻ Yenile</button>' : "") + "</div>" +
        relShown.map((u) => {
          const k = put(u);
          const on = (sh.scaFollow || {})[u.artist];
          return '<div class="sca-rel" data-k="' + k + '"><div class="art round">' + (u.thumb ? '<img loading="lazy" decoding="async" src="' + esc(u.thumb) + '" onerror="this.remove()" alt="">' : "") + "</div>" +
            '<div class="t"><div class="nm">' + esc(u.title) + (u.verified ? ' <i class="sca-vf">✓</i>' : "") + "</div>" +
            '<div class="ar mono">♟ ' + fmtK(u.subs) + " · ♫ " + fmtK(u.tracks) + "</div></div>" +
            '<button type="button" class="sca-fbtn' + (on ? " is-on" : "") + '" data-sca="follow" data-id="' + esc(u.artist) + '">' + (on ? "Takiptesin" : "Takip et") + "</button></div>";
        }).join("") : "") +
      (a.fans.length ? '<div class="sca-sh mono"><span>♟ ' + fmtK(a.followers) + " TAKİPÇİ</span></div>" +
        '<div class="sca-fans">' + a.fans.map((u) => '<div class="art round" data-k="' + put(u) + '" title="' + esc(u.title) + '">' +
          (u.thumb ? '<img loading="lazy" decoding="async" src="' + esc(u.thumb) + '" onerror="this.remove()" alt="">' : "") + "</div>").join("") + "</div>" : "") +
      "</aside>";

    const me = a.following;
    const bar = '<div class="sca-bar"><nav class="sca-tabs">' + SCA_TABS.map(([k, n]) => '<button type="button" data-sca-tab="' + k + '"' + (k === t ? ' aria-selected="true"' : "") + ">" + n + "</button>").join("") + "</nav>" +
      '<div class="sca-acts"><button type="button" class="btn" data-sca="station">◉ İstasyon</button>' +
      '<button type="button" class="btn' + (me ? "" : " btn-solid") + '" data-sca="follow" data-id="' + esc(a.id) + '">' + (me ? "♟ Takiptesin" : "♟ Takip et") + "</button>" +
      '<button type="button" class="btn" data-sca="share">⤴ Paylaş</button></div></div>';

    sh.lists = items;
    $("#sheet-list").innerHTML = bar + '<div class="sca-grid"><div class="sca-main">' + main + "</div>" + side + "</div>";
    loadWaves($("#sheet-list"));
    loadListCards($("#sheet-list"));
  }

  /** Sanatçı sayfası: sekmenin sonuna yaklaşınca sonraki sayfayı getir. */
  function scaMore() {
    if (!sh || !sh.sca || sh.scaBusy) return;
    const a = sh.sca, t = sh.scaTab;
    const url = t !== "all" && a.next && a.next[t];
    if (!url) return;
    const cur = sh;
    cur.scaBusy = true;
    call("scMore", url).then((d) => {
      const seen = new Set(a[t].map((x) => x.id || x.url));
      a[t] = a[t].concat((d.items || []).filter((x) => !seen.has(x.id || x.url)));
      a.next[t] = d.next || null;
    }).catch((e) => { a.next[t] = null; toast("devamı alınamadı: " + e.message, true); })
      .finally(() => { cur.scaBusy = false; if (sh === cur && cur.scaTab === t) { renderSheet(); setTimeout(scaCheck, 50); } });
  }
  function scaCheck() {
    const b = $("#sheet-body");
    if (sh && sh.sca && b.scrollTop + b.clientHeight > b.scrollHeight - 900) scaMore();
  }

  if (HAS_SC) {
    $("#sheet-body").addEventListener("scroll", scaCheck, { passive: true });
    // Sekmeler, takip, paylaş, istasyon: satır tıklamasından önce yakala.
    $("#sheet-list").addEventListener("click", (e) => {
      if (!sh || !sh.sca) return;
      const tb = e.target.closest("[data-sca-tab]");
      const b = e.target.closest("[data-sca]");
      if (!tb && !b) return;
      e.stopPropagation();
      if (tb) { sh.scaTab = tb.dataset.scaTab; renderSheet(); $("#sheet-body").scrollTo({ top: 0 }); setTimeout(scaCheck, 50); return; }
      const a = sh.sca;
      const act = b.dataset.sca;
      if (act === "refresh") { sh.scaRel = (sh.scaRel || 0) + 3; renderSheet(); }
      else if (act === "share") {
        (navigator.clipboard && a.url ? navigator.clipboard.writeText(a.url) : Promise.reject(new Error("bağlantı yok")))
          .then(() => toast("⤴ bağlantı kopyalandı")).catch((er) => toast("kopyalanamadı: " + er.message, true));
      } else if (act === "station") {
        const pool = [].concat(a.popular, a.recent).filter((x, i, arr) => x.kind === "song" && arr.findIndex((y) => y.id === x.id) === i);
        if (pool.length) { enqueue(pool, "shuffle"); toast("◉ " + a.name + " istasyonu"); } else toast("parça yok", true);
      } else if (act === "follow") {
        const id = b.dataset.id;
        const self = id === a.id;
        const now = self ? !!a.following : !!(sh.scaFollow || {})[id];
        const cur = sh;
        call("scFollow", id, String(!now)).then(() => {
          if (self) a.following = !now; else (cur.scaFollow = cur.scaFollow || {})[id] = !now;
          toast(!now ? "♟ takip edildi" : "takip bırakıldı");
          if (sh === cur) renderSheet();
        }).catch((er) => toast("olmadı: " + er.message, true));
      }
    }, true);
  }

  /** Akış (SoundCloud): takip ettiklerinin paylaşımları. */
  let feedItems = [];
  let feedAt = 0;
  function renderFeed(force) {
    if (!HAS_SC) return;
    const el = $("#feed");
    if (!sc.loggedIn) {
      setHtml(el, '<div class="panel"><div class="panel-head"><h2>AKIŞ</h2></div><p class="mono muted">Akış için SoundCloud hesabınla giriş yap.</p>' +
        '<button class="btn btn-solid" type="button" id="feed-login">GİRİŞ YAP</button></div>');
      $("#feed-login").addEventListener("click", () => { openSettings(); openSub("acct"); });
      return;
    }
    const draw = () => {
      const cur = S.cur && S.cur.id;
      setHtml(el, feedItems.length ? feedItems.map((x, k) =>
        '<div class="feed-it' + (x.id === cur ? " is-cur" : "") + '" data-f="' + k + '">' +
        '<div class="feed-by mono"><b>' + esc(x.by || x.artist) + "</b> " + (x.repost ? "repostladı" : "parça paylaştı") + "</div>" +
        '<div class="feed-row">' + itemArt(Object.assign({}, x, { known: false })) +
        '<div class="feed-t"><button type="button" class="feed-play" data-play="' + k + '">' + (x.id === cur && S.playing ? "❚❚" : "▶") + "</button>" +
        '<div><div class="feed-ar">' + esc(x.artist) + '</div><div class="feed-nm">' + esc(x.title) + "</div>" +
        '<div class="feed-meta mono">' + (x.genre ? "#" + esc(x.genre) + " · " : "") + "▶ " + fmtK(x.plays) + " · ♥ " + fmtK(x.likes) + " · " + fmt(x.dur) + "</div></div></div>" +
        '<button type="button" class="feed-more" data-menu="' + k + '">⋯</button></div></div>').join("")
        : '<div class="empty-box">akış boş</div>');
    };
    if (!force && feedItems.length && Date.now() - feedAt < 5 * 60e3) { draw(); return; }
    spinner($("#feed-spin"), true);
    call("scFeed").then((d) => { feedItems = d || []; feedAt = Date.now(); draw(); })
      .catch((e) => { setHtml(el, '<div class="empty-box">akış alınamadı: ' + esc(e.message) + "</div>"); })
      .finally(() => spinner($("#feed-spin"), false));
  }

  // --- alt çalar çubuğu ---
  let volDrag = false, pbSeekDrag = false;
  function renderBar(c, playing) {
    setIco($("#pb-play"), playing ? "pause" : "play");
    // Akış süreyi henüz bildirmediyse şarkının kayıtlı süresi: çizgi yine ilerlesin.
    const dur = S.dur || (c.dur || 0) * 1000;
    $("#pb-time").textContent = fmt((S.pos || 0) / 1000) + " / " + fmt(dur / 1000);
    if (!pbSeekDrag) $("#pb-seek").value = dur ? Math.min(1000, Math.round(((S.pos || 0) / dur) * 1000)) : 0;
    $("#pb-seek").style.setProperty("--p", ($("#pb-seek").value / 10) + "%");
    const known = lib.find((x) => x.id === c.id);
    const liked = c.sc ? !!(scPage.data && scPage.data.id === c.id ? scPage.data.liked : known && known.liked) : !!(known && known.liked);
    setIco($("#pb-like"), liked ? "heartOn" : "heart");
    $("#pb-like").classList.toggle("is-on", liked);
    $("#pb-rep").setAttribute("aria-pressed", String(!!S.repeat));
    setIco($("#pb-rep"), S.repeat === 1 ? "repeat1" : "repeat");
    if (!volDrag && typeof S.volume === "number") $("#pb-vol").value = S.volume;
    $("#pb-vol").style.setProperty("--p", (($("#pb-vol").value / 130) * 100).toFixed(1) + "%");
    setIco($("#pb-mute"), (S.volume || 0) === 0 ? "mute" : "vol");
    if (playerOpen && MODE === "sc") scTick();
    tickSearchCards();
  }

  function toggleLike(c) {
    if (!c) return;
    if (c.sc && sc.loggedIn) {
      const want = !(scPage.data && scPage.data.id === c.id ? scPage.data.liked : (lib.find((x) => x.id === c.id) || {}).liked);
      call("scLike", c.id, want).then(() => {
        if (scPage.data && scPage.data.id === c.id) { scPage.data.liked = want; scPage.data.likes += want ? 1 : -1; renderScPage(); }
        toast(want ? "♥ SoundCloud'da beğenildi" : "beğeni kaldırıldı");
      }).catch((e) => toast(e.message, true));
      return;
    }
    const known = lib.find((x) => x.id === c.id);
    FM.like(c.id, !(known && known.liked));
    setTimeout(poll, 100);
  }

  // --- SoundCloud parça sayfası ---
  const scPage = { id: null, data: null, wave: null, comments: [], busy: false };
  function scActive() { return HAS_SC && playerView === "page" && S.cur && S.cur.sc; }

  function loadScPage(id) {
    if (scPage.id === id) return;
    scPage.id = id; scPage.data = null; scPage.wave = null; scPage.comments = [];
    renderScPage();
    spinner($("#sc-cspin"), true);
    call("scTrack", id).then((d) => {
      if (scPage.id !== id) return;
      scPage.data = d; renderScPage();
      if (d.waveform) call("scWave", d.waveform).then((w) => { if (scPage.id === id) { scPage.wave = w; drawWave(); } }).catch(() => {});
      return call("scComments", id).then((c) => { if (scPage.id === id) { scPage.comments = c || []; renderComments(); } });
    }).catch((e) => toast("parça bilgisi alınamadı: " + e.message, true)).finally(() => spinner($("#sc-cspin"), false));
  }

  function renderScPage() {
    const on = scActive();
    $("#player").classList.toggle("is-sc", !!on);
    ["#sc-hero", "#sc-comments", "#sc-side"].forEach((q) => { $(q).hidden = !on; });
    if (!on) return;
    const c = S.cur, d = scPage.data;
    $("#sc-title").textContent = (d && d.title) || c.title;
    $("#sc-artist").textContent = (d && d.user.name) || c.artist || "—";
    $("#sc-tsub").textContent = d ? [d.genre && "#" + d.genre, ago(d.created)].filter(Boolean).map((x) => " · " + x).join("") : "";
    const art = (d && d.thumb) || c.thumb || "";
    const a = $("#sc-art");
    if (a.dataset.src !== art) { a.dataset.src = art; a.innerHTML = art ? '<img src="' + esc(art) + '" alt="" onerror="this.remove()">' : ""; }
    $("#sc-likes").textContent = d ? fmtK(d.likes) : "—";
    $("#sc-like").classList.toggle("is-on", !!(d && d.liked));
    $("#sc-like").firstChild.textContent = d && d.liked ? "♥ " : "♡ ";
    const me = $("#sc-me");
    const mp = (d && d.me && d.me.photo) || sc.photo || "";
    if (me.dataset.src !== mp) { me.dataset.src = mp; me.innerHTML = mp ? '<img src="' + esc(mp) + '" alt="">' : ""; }
    $("#sc-cform").hidden = !(d && d.loggedIn && d.commentable);
    if (d) {
      $("#sc-uname").textContent = d.user.name;
      $("#sc-usub").textContent = fmtK(d.user.followers) + " takipçi · " + fmtK(d.user.tracks) + " parça" + (d.user.city ? " · " + d.user.city : "");
      const av = $("#sc-uav");
      if (av.dataset.src !== d.user.avatar) { av.dataset.src = d.user.avatar; av.innerHTML = d.user.avatar ? '<img src="' + esc(d.user.avatar) + '" alt="">' : ""; }
      $("#sc-plays").textContent = fmtK(d.plays);
      $("#sc-likes2").textContent = fmtK(d.likes);
      $("#sc-reposts").textContent = fmtK(d.reposts);
      $("#sc-desc").hidden = !d.desc;
      $("#sc-desc").textContent = d.desc || "";
    }
    renderComments();
    drawWave();
    scTick();
  }

  function renderComments() {
    const list = scPage.comments || [];
    const d = scPage.data;
    $("#sc-ccount").textContent = (d ? fmtK(Math.max(d.comments, list.length)) : list.length) + " YORUM";
    $("#sc-clist").innerHTML = list.length ? list.map((c, i) =>
      '<div class="sc-c"><span class="art sc-cav">' + (c.avatar ? '<img loading="lazy" decoding="async" src="' + esc(c.avatar) + '" alt="">' : "") + "</span>" +
      '<div class="sc-cbody"><div class="sc-cmeta"><b>' + esc(c.user) + "</b>" +
      (c.at >= 0 ? ' · <button type="button" class="sc-at mono" data-at="' + c.at + '">' + fmt(c.at / 1000) + "</button>" : "") +
      ' · <span class="muted">' + esc(ago(c.created)) + "</span></div>" +
      '<div class="sc-ctext">' + esc(c.body) + "</div></div></div>").join("")
      : '<p class="muted mono" style="font-size:.8rem">henüz yorum yok</p>';
    // Dalga formunun altındaki yorum avatarları (zamanına göre).
    const dur = (d && d.dur) || S.dur || 1;
    const marks = list.filter((c) => c.at >= 0).slice(0, 120);
    $("#sc-cmarks").innerHTML = marks.map((c) =>
      '<span class="sc-cm" style="left:' + Math.min(99.5, (c.at / dur) * 100).toFixed(2) + '%" data-at="' + c.at + '" title="' + esc(c.user + ": " + c.body) + '">' +
      (c.avatar ? '<img loading="lazy" decoding="async" src="' + esc(c.avatar) + '" alt="">' : "") + "</span>").join("");
  }

  function drawWave() {
    const cv = $("#sc-canvas");
    if (!cv || $("#sc-hero").hidden) return;
    const w = cv.clientWidth, h = cv.clientHeight;
    if (!w || !h) return;
    const dpr = window.devicePixelRatio || 1;
    if (cv.width !== Math.round(w * dpr)) { cv.width = Math.round(w * dpr); cv.height = Math.round(h * dpr); }
    const g = cv.getContext("2d");
    g.setTransform(dpr, 0, 0, dpr, 0, 0);
    g.clearRect(0, 0, w, h);
    const bars = scPage.wave || [];
    const n = bars.length || 120;
    const bw = w / n;
    const frac = S.dur ? S.pos / S.dur : 0;
    const base = h * 0.68;
    const cs = getComputedStyle(document.documentElement);
    const played = cs.getPropertyValue("--wave-played").trim() || cs.getPropertyValue("--text").trim() || "#fff";
    const rest = cs.getPropertyValue("--wave-rest").trim() || cs.getPropertyValue("--text-3").trim() || "#888";
    for (let i = 0; i < n; i++) {
      const v = bars.length ? Math.max(0.04, bars[i]) : 0.06;
      const x = i * bw;
      g.fillStyle = i / n < frac ? played : rest;
      const up = v * base;
      g.fillRect(x, base - up, Math.max(1, bw - 1), up);
      g.globalAlpha = 0.35;
      g.fillRect(x, base + 1, Math.max(1, bw - 1), v * (h - base - 1));
      g.globalAlpha = 1;
    }
  }

  let bubbleAt = -1;
  function scTick() {
    if (!scActive()) { if (playerOpen) renderScPage(); return; }
    if (S.cur.id !== scPage.id) { loadScPage(S.cur.id); return; }
    $("#sc-pos").textContent = fmt((S.pos || 0) / 1000);
    $("#sc-dur").textContent = fmt((S.dur || (scPage.data && scPage.data.dur) || 0) / 1000);
    setIco($("#sc-play"), S.want && S.state !== 4 ? "pause" : "play");
    const inp = $("#sc-cin");
    if (document.activeElement !== inp) inp.placeholder = fmt((S.pos || 0) / 1000) + "'da yorum yap";
    drawWave();
    // Çalan saniyeye denk gelen yorum: dalganın üstünde kısa bir balon.
    const pos = S.pos || 0;
    const hit = (scPage.comments || []).find((c) => c.at >= 0 && c.at <= pos && pos - c.at < 2500);
    const bub = $("#sc-bubble");
    if (hit && hit.at !== bubbleAt) {
      bubbleAt = hit.at;
      bub.innerHTML = "<b>" + esc(hit.user) + "</b> " + esc(hit.body);
      bub.style.left = Math.min(80, (hit.at / (S.dur || 1)) * 100) + "%";
      bub.hidden = false;
      clearTimeout(scTick.t);
      scTick.t = setTimeout(() => { bub.hidden = true; }, 3500);
    }
  }

  // Mod anahtarı (YouTube Music / SoundCloud)
  if (HAS_SC) $("#modesw").addEventListener("click", (e) => { const b = e.target.closest("[data-mode]"); if (b) setMode(b.dataset.mode); });
  else { $("#modesw").hidden = true; $("#opt-start").hidden = true; }
  if (!DESKTOP) renderModeUi();

  if (DESKTOP) {
    // Arama kutusu üst çubukta (geniş ekranda ortada).
    $(".topbar").insertBefore($("#s-form"), $("#gear"));
    $("#s-q").addEventListener("focus", () => { if (tab !== "search" && $("#s-q").value.trim()) go("search"); });
    // Üst çubuktan arama yapınca açık sayfayı kapatıp sonuçları göster.
    $("#s-form").addEventListener("submit", () => { closePlayer(true); closeSettings(); closeSheetAll(); if (tab !== "search") go("search"); });
    // Geri / ileri
    $("#nav-back").addEventListener("click", () => {
      if ($$(".scrim").length) { closeMenu(); return; }
      if (playerOpen) { closePlayer(); return; }
      if (settingsOpen) { $("#settings-close").click(); return; }
      if (!$("#sheet").hidden) { closeSheet(); renderSideLists(); return; }
      if (tab !== "home") go("home");
    });
    $("#nav-fwd").addEventListener("click", () => { if (fwdStack.length) { openSheet(fwdStack.pop(), true); renderSideLists(); } });
    // Fare geri/ileri tuşları
    // (Linux penceresi bu tuşları sayfaya iletmiyor; orada pencere window.fmNav'ı çağırıyor.)
    window.fmNav = (dir) => $(dir < 0 ? "#nav-back" : "#nav-fwd").click();
    window.addEventListener("mouseup", (e) => {
      if (e.button !== 3 && e.button !== 4) return;
      e.preventDefault();
      window.fmNav(e.button === 3 ? -1 : 1);
    });
    // Sol menü
    $("#side-new").addEventListener("click", () => ask("YENİ LİSTE", "", (name) => { FM.createPlaylist(name, "[]"); toast("≡ oluşturuldu: " + name); renderSideLists(); }));
    $("#side-lists").addEventListener("click", (e) => {
      const b = e.target.closest("[data-pl]");
      if (!b) return;
      closePlayer(true); closeSettings();
      openPlaylist(b.dataset.pl);
      renderSideLists();
    });
    // Ana sayfa: ‹ › kaydır, "Diğer" hepsini aç / kapat
    document.addEventListener("click", (e) => {
      const ar = e.target.closest(".hs-arrow");
      const mo = e.target.closest(".hs-more");
      if (!ar && !mo) return;
      e.stopPropagation();
      const sec = e.target.closest(".hs");
      const hs = $(".hscroll", sec);
      if (mo) { sec.classList.toggle("is-all"); mo.textContent = sec.classList.contains("is-all") ? "Daralt" : "Diğer"; return; }
      hs.scrollBy({ left: Number(ar.dataset.dir) * hs.clientWidth * 0.9, behavior: "smooth" });
    }, true);
    // Alt çalar çubuğu
    $("#pb-prev").addEventListener("click", () => { FM.prev(); setTimeout(poll, 100); });
    $("#pb-play").addEventListener("click", () => { FM.toggle(); setTimeout(poll, 100); });
    $("#pb-next").addEventListener("click", () => { FM.next(); setTimeout(poll, 100); });
    $("#pb-rep").addEventListener("click", () => { FM.repeat(); setTimeout(poll, 100); });
    $("#pb-shuf").addEventListener("click", () => { FM.shuffleUpcoming(); toast("⤮ sıradakiler karıştırıldı"); setTimeout(poll, 100); });
    $("#pb-open").addEventListener("click", () => { if (playerOpen) closePlayer(); else openPlayer(); });
    $("#pb-like").addEventListener("click", () => toggleLike(S.cur));
    $("#pb-more").addEventListener("click", () => { if (S.cur) openSongMenu(S.cur, { kind: "now" }); });
    const seekBar = $("#pb-seek");
    seekBar.addEventListener("input", () => { pbSeekDrag = true; $("#pb-time").textContent = fmt((seekBar.value / 1000) * (S.dur || 0) / 1000) + " / " + fmt((S.dur || 0) / 1000); });
    seekBar.addEventListener("change", () => { FM.seek(Math.round((seekBar.value / 1000) * (S.dur || 0))); pbSeekDrag = false; setTimeout(poll, 100); });
    const vol = $("#pb-vol");
    let volT = 0;
    vol.addEventListener("input", () => {
      volDrag = true;
      clearTimeout(volT);
      volT = setTimeout(() => { FM.setVolume(Number(vol.value)); volDrag = false; }, 60);
    });
    let lastVol = 100;
    $("#pb-mute").addEventListener("click", () => {
      const v = Number(vol.value);
      if (v > 0) { lastVol = v; FM.setVolume(0); vol.value = 0; } else { FM.setVolume(lastVol || 100); vol.value = lastVol || 100; }
      setTimeout(poll, 100);
    });
    // Uygulama gibi dursun, web sayfası izi kalmasın: tarayıcının sağ tık menüsü, resim/bağlantı
    // sürükleme ve tarayıcı kısayolları (yenile, yazdır, kaydet, kaynak, geliştirici araçları,
    // yakınlaştırma) kapalı. Yazı alanlarında kes/kopyala/yapıştır kısayolları çalışmaya devam eder.
    document.addEventListener("contextmenu", (e) => {
      // Yazı kutularında sistemin kes / kopyala / yapıştır menüsü kalsın.
      if (e.target.closest && e.target.closest("input[type=text], input[type=search], input:not([type]), textarea, [contenteditable=true]")) return;
      e.preventDefault();
      ctxMenuAt(e);
    });
    document.addEventListener("dragstart", (e) => { if (!e.target.closest || !e.target.closest("[draggable=true]")) e.preventDefault(); });
    document.addEventListener("keydown", (e) => {
      const k = (e.key || "").toLowerCase();
      const ctl = e.ctrlKey || e.metaKey;
      if (k === "f5" || k === "f12" || k === "f3" || k === "f7" || (e.altKey && (k === "arrowleft" || k === "arrowright" || k === "home"))
        || (ctl && ["r", "p", "s", "u", "o", "n", "t", "g", "h", "j", "d", "+", "=", "-", "0", "f"].includes(k))
        || (ctl && e.shiftKey && ["i", "j", "c", "r", "delete"].includes(k))) {
        e.preventDefault();
        if (e.altKey && k === "arrowleft") window.fmNav && window.fmNav(-1);
        if (e.altKey && k === "arrowright") window.fmNav && window.fmNav(1);
      }
    }, true);
    window.addEventListener("wheel", (e) => { if (e.ctrlKey) e.preventDefault(); }, { passive: false });
    // Klavye: boşluk çal/duraklat, ←/→ 5 sn (yazı alanında değilken)
    document.addEventListener("keydown", (e) => {
      if (e.key === "Escape" && !e.target.closest("input, textarea")) { window.onBack(); return; }
      if (e.target.closest("input, textarea") || e.ctrlKey || e.metaKey || e.altKey) return;
      if (e.code === "Space") { e.preventDefault(); FM.toggle(); setTimeout(poll, 100); }
      else if (e.code === "ArrowRight" && S.dur) FM.seek(Math.min(S.dur, (S.pos || 0) + 5000));
      else if (e.code === "ArrowLeft" && S.dur) FM.seek(Math.max(0, (S.pos || 0) - 5000));
    });


    renderModeUi();
  }
  // SoundCloud: akış ve parça sayfası (masaüstü ve telefon).
  if (HAS_SC) {
    // Akış
    $("#feed-refresh").addEventListener("click", () => renderFeed(true));
    $("#feed").addEventListener("click", (e) => {
      const p = e.target.closest("[data-play]"), m = e.target.closest("[data-menu]");
      if (p) {
        const x = feedItems[Number(p.dataset.play)];
        if (S.cur && S.cur.id === x.id) FM.toggle(); else enqueue([x], "now");
        setTimeout(() => { poll(); renderFeed(); }, 150);
      } else if (m) openSongMenu(feedItems[Number(m.dataset.menu)], { kind: "search" });
    });
    // SoundCloud parça sayfası
    $("#sc-play").addEventListener("click", () => { FM.toggle(); setTimeout(poll, 100); });
    $("#sc-like").addEventListener("click", () => {
      if (!sc.loggedIn) { toast("beğenmek için SoundCloud'a giriş yap"); return; }
      toggleLike(S.cur);
    });
    $("#sc-artist").addEventListener("click", () => {
      const d = scPage.data;
      if (!d || !d.user.id) return;
      closePlayer(true);
      openArtist("sc:" + d.user.id, d.user.name, d.user.avatar);
    });
    $("#sc-copy").addEventListener("click", () => {
      const u = scPage.data && scPage.data.url;
      if (!u) return;
      (navigator.clipboard ? navigator.clipboard.writeText(u) : Promise.reject(new Error("pano yok")))
        .then(() => toast("⧉ bağlantı kopyalandı")).catch(() => toast(u));
    });
    $("#sc-add").addEventListener("click", () => { if (S.cur) openSongMenu(S.cur, { kind: "now" }); });
    $("#sc-more").addEventListener("click", () => { if (S.cur) openSongMenu(S.cur, { kind: "now" }); });
    const seekWave = (e) => {
      const r = $("#sc-canvas").getBoundingClientRect();
      const f = Math.min(1, Math.max(0, (e.clientX - r.left) / r.width));
      if (S.dur) { FM.seek(Math.round(f * S.dur)); setTimeout(poll, 100); }
    };
    $("#sc-canvas").addEventListener("click", seekWave);
    $("#sc-cmarks").addEventListener("click", (e) => { const m = e.target.closest("[data-at]"); if (m) { FM.seek(Number(m.dataset.at)); setTimeout(poll, 100); } });
    $("#sc-clist").addEventListener("click", (e) => { const m = e.target.closest("[data-at]"); if (m) { FM.seek(Number(m.dataset.at)); setTimeout(poll, 100); } });
    $("#sc-cform").addEventListener("submit", (e) => {
      e.preventDefault();
      const inp = $("#sc-cin");
      const text = inp.value.trim();
      if (!text || !S.cur) return;
      const at = S.pos || 0;
      inp.disabled = true;
      call("scComment", S.cur.id, text, at).then(() => {
        scPage.comments.unshift({ id: 0, body: text, at, created: new Date().toISOString(), user: sc.name || "sen", avatar: sc.photo || "" });
        if (scPage.data) scPage.data.comments++;
        renderComments();
        inp.value = "";
        toast("✓ yorum gönderildi");
      }).catch((err) => toast("yorum gönderilemedi: " + err.message, true)).finally(() => { inp.disabled = false; });
    });
    window.addEventListener("resize", () => { if (playerOpen) drawWave(); });
  }

  applyUi();
  renderPrefs();
  renderAccount();
  try { poll(); } catch (e) { showErr(e.message + " (ilk yükleme)"); }
  setInterval(() => { try { poll(); } catch (e) { showErr(e.message); } }, 500);
  renderHome();
  try { if (FM.boot) FM.boot("ready"); } catch (e) { /* yok */ }

  // --- tarayıcıda geliştirme için sahte köprü ----------------------------------------------------------

  function mockBridge() {
    const songs = [];
    const titles = [
      ["Gesi Bağları", "Barış Manço"], ["Arkadaşım Eşek", "Barış Manço"], ["Kara Sevda", "Cem Karaca"],
      ["Islak Islak", "Cem Karaca"], ["Sarı Laleler", "Erkin Koray"], ["Cemalim", "Erkin Koray"],
      ["Gönül Sabreyle", "Selda Bağcan"], ["Yaz Gülü", "Kâzım Koyuncu"], ["Hadi Bakalım", "Sezen Aksu"],
      ["Rüzgar", "Mor ve Ötesi"], ["Bir Derdim Var", "mor ve ötesi"], ["Unuttun mu Beni", "Duman"],
    ];
    titles.forEach(([t, a], i) => songs.push({ id: "yt:mock" + i, title: t, artist: a, dur: 180 + i * 13, thumb: "", dl: i % 3 !== 2, local: false, liked: i === 1, addedAt: Date.now() - i * 1e6 }));
    const q = songs.slice(0, 7).map((s) => s.id);
    const st = { index: 2, pos: 61000, playing: true, repeat: 0 };
    let qr = 1, lr = 1;
    const lists = [{ id: "p1", name: "yol şarkıları", songs: ["yt:mock0", "yt:mock3", "yt:mock5"] }];
    const find = (id) => songs.find((s) => s.id === id);
    setInterval(() => { if (st.playing) st.pos += 500; }, 500);
    return {
      version: () => "0.1.dev",
      state: () => JSON.stringify({
        ready: true, playing: st.playing, want: st.playing, state: 3, index: st.index, count: q.length,
        pos: st.pos, dur: (find(q[st.index]) || {}).dur * 1000 || 0, repeat: st.repeat, cur: find(q[st.index]) || null,
        strev: 1, sync: window.MOCK_SYNC || { signed: true, peers: [], near: [{ id: "a", name: "masaüstü" }], pair: null },
        qrev: qr, lrev: lr, drev: 1, dlActive: 1, online: true,
        update: { phase: "latest", current: "0.1.dev", latest: "v0.1.dev", notes: "", progress: 0, error: null },
      }),
      queue: () => JSON.stringify(q.map(find)),
      play: () => { st.playing = true; }, pause: () => { st.playing = false; }, toggle: () => { st.playing = !st.playing; },
      next: () => { st.index = Math.min(q.length - 1, st.index + 1); st.pos = 0; },
      prev: () => { st.index = Math.max(0, st.index - 1); st.pos = 0; },
      seek: (ms) => { st.pos = ms; }, jump: (i) => { st.index = i; st.pos = 0; },
      repeat: () => { st.repeat = { 0: 2, 2: 1, 1: 0 }[st.repeat]; },
      enqueue: (json, mode, start) => {
        const a = JSON.parse(json).map((s) => s.id);
        if (mode === "end") q.push(...a);
        else if (mode === "replace" || mode === "shuffle") { q.length = 0; q.push(...a); st.index = start || 0; }
        else q.splice(st.index + 1, 0, ...a);
        qr++; return a.length;
      },
      move: (f, t) => { q.splice(t, 0, q.splice(f, 1)[0]); qr++; },
      remove: (i) => { q.splice(i, 1); qr++; }, clearUpcoming: () => { q.length = st.index + 1; qr++; }, clearQueue: () => { q.length = 0; qr++; },
      shuffleUpcoming: () => { qr++; }, saveQueue: () => "p2",
      library: () => JSON.stringify(songs), remember: () => 1, like: () => { lr++; }, deleteDownload: () => {}, forget: () => {},
      stats: () => JSON.stringify({ songs: songs.length, downloaded: 8, local: 0, bytes: 52e6 }),
      playlists: () => JSON.stringify(lists.map((p) => ({ id: p.id, name: p.name, count: p.songs.length, dl: 2, cover: p.songs[0], yt: p.id === "p1", ids: p.songs, coverV: "0-0", custom: false, src: null }))),
      playlist: (id) => { const p = lists.find((x) => x.id === id); return p ? JSON.stringify({ id: p.id, name: p.name, songs: p.songs.map(find) }) : "null"; },
      createPlaylist: () => "p3", addToPlaylist: () => 1, plRemove: () => {}, plMove: () => {}, plRename: () => {}, plDelete: () => {},
      download: () => 1,
      downloads: () => JSON.stringify([{ id: "yt:mock2", title: "Kara Sevda", state: "run", progress: 0.42, error: null }, { id: "yt:mock5", title: "Cemalim", state: "done", progress: 1, error: null }]),
      dlCancel: () => {}, dlClear: () => {},
      search: (req, q, f) => setTimeout(() => window.FMcb(req, JSON.stringify({ ok: true, data: f === "artists"
        ? [{ kind: "artist", artist: "UC1", title: "TV Girl", subs: 1240000, thumb: "" }]
        : songs.slice(3, 9).map((s) => Object.assign({ kind: "song" }, s)) })), 600),
      importLink: (req) => setTimeout(() => window.FMcb(req, JSON.stringify({ ok: true, data: { name: "örnek liste", songs: songs.slice(0, 5) } })), 600),
      openList: (req) => setTimeout(() => window.FMcb(req, JSON.stringify({ ok: true, data: { name: "albüm", songs: songs.slice(2, 8) } })), 600),
      scanLocal: (req) => setTimeout(() => window.FMcb(req, JSON.stringify({ ok: true, data: { count: 0 } })), 300),
      prefs: () => JSON.stringify({ quality: "high", autoDl: "wifi", tap: "now", skipOffline: "true", dlWifiOnly: "false" }),
      home: (req) => setTimeout(() => window.FMcb(req, JSON.stringify({ ok: true, data: [
        { title: "Hızlı seçim", strap: "", rows: false, items: songs.slice(0, 9).map((x) => Object.assign({ kind: "song" }, x)) },
        { title: "Unutulan favoriler", strap: "", rows: false, items: songs.slice(3, 9).map((x) => Object.assign({ kind: "song" }, x)) },
        { title: "Karışıklar", strap: "senin için", rows: false, items: [{ kind: "list", list: "RDTMAK", title: "Mix 1", artist: "Barış Manço, Cem Karaca", thumb: "" }] },
      ] })), 500),
      openYt: (req) => setTimeout(() => window.FMcb(req, JSON.stringify({ ok: true, data: { name: "Mix 1", songs: songs.slice(1, 6) } })), 500),
      jsError: () => {},
      suggestions: () => JSON.stringify(songs.slice(8, 12).map((x) => Object.assign({ kind: "song" }, x))),
      refreshSuggestions: () => {},
      suggestChips: () => JSON.stringify({ chips: [{ title: "Hepsi", sel: true }, { title: "Tanıdık" }, { title: "Keşfet" }, { title: "Sakin" }, { title: "Türkçe" }], sel: -1 }),
      setSuggestChip: () => {},
      similar: (req) => setTimeout(() => window.FMcb(req, JSON.stringify({ ok: true, data: { name: "mix", songs: songs.slice(8, 12) } })), 300),
      boot: () => {}, touch: () => {}, pickCover: () => {}, removeCover: () => {},
      artist: (req) => setTimeout(() => window.FMcb(req, JSON.stringify({ ok: true, data: {
        name: "Frizk", thumb: "", banner: "", monthly: "13,2 Mn aylık dinleyici", subs: "240 B", radio: "RDEM1", shuffle: "RDAO1", all: "OLAK1",
        songsTitle: "En çok dinlenen şarkılar",
        songs: songs.slice(0, 5).map((x, i) => Object.assign({}, x, { views: (113 - i * 20) + " Mn oynatma", album: "" })),
        lists: [],
        shelves: [
          { title: "Albümler", items: [{ kind: "list", list: "OLAK2", title: "Blue Hour Mind", sub: "2025", thumb: "" }, { kind: "list", list: "OLAK3", title: "Forgotten Arcade", sub: "2023", thumb: "" }] },
          { title: "Tekliler ve EP'ler", items: [{ kind: "list", list: "OLAK4", title: "unnatural", sub: "Tekli · 2026", thumb: "" }, { kind: "list", list: "OLAK5", title: "I Never Feel Alone", sub: "Tekli · 2026", thumb: "" }] },
          { title: "Videolar", wide: true, items: [{ kind: "song", id: "yt:v1", title: "ALL MY FELLAS", sub: "Frizk · 12 Mn görüntüleme", thumb: "" }] },
        ] } })), 400),
      account: () => JSON.stringify({ loggedIn: true, name: "Flux", handle: "@fluxthedew", photo: "", syncedAt: Date.now() - 36e5 }),
      login: () => {}, logout: () => {},
      syncAccount: (req) => setTimeout(() => window.FMcb(req, JSON.stringify({ ok: true, data: { lists: 4, songs: 212 } })), 1500),
      syncList: (req) => setTimeout(() => window.FMcb(req, JSON.stringify({ ok: true, data: { songs: 40 } })), 600),
      listening: (req, r) => setTimeout(() => window.FMcb(req, JSON.stringify({ ok: true, data: {
        rev: 1, empty: false, since: "3 Ocak 2026", ms: 92e6, before: 80e6, plays: 412, songs: 96, fresh: 31, artists: 40, streak: 6, streakBest: 14,
        bars: Array.from({ length: { week: 7, month: 30, year: 12, all: 4 }[r] }, (_, i) => ({ label: r === "all" ? String(2023 + i) : r === "year" ? "Oca" : String(i + 1), full: r === "all" ? String(2023 + i) : r === "year" ? "Ocak 2026" : i + 1 + " Ocak 2026", ms: (i * 37 % 11) * 6e5 })),
        topSongs: songs.slice(0, 10).map((x, i) => ({ song: x.id, title: x.title, artist: x.artist, plays: 40 - i * 3, ms: 9e6 - i * 7e5, lib: x })),
        topArtists: songs.slice(0, 10).map((x, i) => ({ song: x.id, title: x.artist, artist: "", plays: 90 - i * 8, ms: 3e7 - i * 28e5 })),
        hours: Array.from({ length: 168 }, (_, i) => (i % 24 > 17 ? (i * 7 % 13) * 2e5 : i % 24 > 8 ? (i % 5) * 1e5 : 0)),
      } })), 200),
      syncAsk: () => {}, syncAnswer: () => {}, syncForget: () => {},
      clearListening: (req) => setTimeout(() => window.FMcb(req, JSON.stringify({ ok: true, data: true })), 100),
      setPref: () => {}, checkUpdate: () => {}, installUpdate: () => {}, restartApp: () => {},
      logs: () => "[]", clearLogs: () => {},
    };
  }
})();
