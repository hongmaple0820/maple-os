/*!
 * Maple Portal Pure Data Client (v2.2.0) — Zero-UI Federated SSOT Client for Subsites
 *
 * Strictly DATA-ONLY (no CSS injection, no DOM templating):
 * Each subsite renders Sponsors, Works Matrix, Friends, and its OWN local announcements
 * using its own native theme, typography, and layout components.
 *
 * Unified Carousel & Instant QR Helpers (v2.2.0):
 * - `MAX_CAROUSEL_DOTS = 5` & `computePaginationWindow(activeIndex, total, maxDots = 5)`:
 *   guarantees pagination dots NEVER exceed 5 even when a subsite has 6+ notices/slides.
 * - Unified 3-QR Master Assets (`resolveCommunityQrUrls` + `bindResilientImg` / `bindInstantQrImg`):
 *   wechat (Group QR), zsxq (Knowledge Planet QR), wechatPublic (Official Account QR) —
 *   renders release-synced local backup at 0ms (zero blank box during edge cold start),
 *   then silently probes master `/api/assets/<key>` off-screen via `new Image()` and
 *   hot-swaps seamlessly once decoded (`naturalWidth > 0`).
 *
 * Federated Master Data Sources (https://scale-os.hongmaple.top):
 * - GET /api/sponsors?surface=subsite  (Slot 0 ALWAYS locked to Master Official Site, sponsored:false)
 * - GET /api/works                     (Works Matrix SSOT)
 * - GET /api/friends                   (Friends SSOT, auto-filtering current subsite)
 * - GET /api/assets/{wechat-group-qr,knowledge-planet-qr,wechat-public-qr}
 *
 * Announcements are intentionally EXCLUDED: every subsite owns its own independent announcement system.
 */
(function (global) {
  'use strict';

  var SCHEMA_VERSION = 2;
  var FETCH_TIMEOUT_MS = 3500;
  var CACHE_TTL_MS = 5 * 60 * 1000;
  var RAIL_INTERVAL_MS = 4500;
  var MAX_CAROUSEL_DOTS = 5;
  var MASTER_ORIGIN = 'https://scale-os.hongmaple.top';

  var MASTER_NAV_LINKS = [
    {
      id: 'ai-news',
      label: 'AI 资讯',
      labelEn: 'AI News',
      desc: '每日大模型与开源社区前沿快讯',
      descEn: 'Daily LLM & open-source AI intelligence',
      url: MASTER_ORIGIN + '/ai-news',
    },
    {
      id: 'blog',
      label: '博客',
      labelEn: 'Blog',
      desc: '鸿枫原创工程文章与技术复盘',
      descEn: 'Engineering field notes & original articles',
      url: MASTER_ORIGIN + '/blog',
    },
    {
      id: 'software',
      label: '软件推荐',
      labelEn: 'Software',
      desc: '精选 AI 效率工具与开源软件清单',
      descEn: 'Curated AI productivity tools & software picks',
      url: MASTER_ORIGIN + '/software',
    },
  ];

  var SUBSITE_SELF_ALIASES = {
    'scale-os': ['scale-os', 'scale-os.hongmaple.top'],
    maplesky: ['maplesky', 'maple-sky', 'weather.hongmaple.top', 'maplesky-web.pages.dev'],
    'model-atlas': ['model-atlas', 'modelatlas', 'atlas.hongmaple.top', 'model-atlas.pages.dev'],
    'ai-game-vault': ['ai-game-vault', 'ai-game-box', 'ai-game-vault.hongmaple.top', 'ai-game-vault.pages.dev'],
    'ai-game-box': ['ai-game-vault', 'ai-game-box', 'ai-game-vault.hongmaple.top', 'ai-game-vault.pages.dev'],
    memloom: ['memloom', 'memloom.hongmaple.top', 'hongmaple0820.github.io/memloom'],
    'maple-skills': ['maple-skills', 'skills', 'skills.hongmaple.top'],
    skills: ['maple-skills', 'skills', 'skills.hongmaple.top'],
    'dsh-plugin-pack': ['dsh-plugin-pack', 'dsh-plugins'],
    'magpie-plugin-pack': ['magpie-plugin-pack', 'magpie-plugins'],
    'maple-strike': ['maple-strike', 'maplestrike', 'strike.hongmaple.top'],
    'maple-os': ['maple-os', 'mapleos'],
    'beacon-of-ash': ['beacon-of-ash', 'beaconofash', 'ash.hongmaple.top'],
  };

  var memoryCache = Object.create(null);
  var inflightMap = Object.create(null);

  var EMERGENCY_FALLBACK = {
    sponsors: {
      ok: true,
      schemaVersion: '1.0',
      railIntervalMs: RAIL_INTERVAL_MS,
      authorSite: {
        id: 'author-site',
        kind: 'author',
        slot: 0,
        name: '鸿枫 · 作者官网',
        nameEn: 'hongmaple · Official Site',
        mark: 'HM',
        url: MASTER_ORIGIN + '/',
        displayUrl: 'scale-os.hongmaple.top',
        sponsored: false,
        badge: '作者官网',
        badgeEn: 'Author Site',
        tagline: 'SCALE OS 与 Memloom 作者 · 更多作品、AI 资讯与工程方法论',
        taglineEn: 'Author of SCALE OS & Memloom — more works, AI intelligence & engineering methodology',
        bannerText: 'SCALE OS 与 Memloom 作者 · 更多作品与工程方法论',
        bannerTextEn: 'Author of SCALE OS & Memloom — more projects & field notes',
        ctaLabel: '访问作者官网',
        ctaLabelEn: 'Visit Author Site',
      },
      sponsors: [
        {
          id: 'opendesign-ai',
          kind: 'partner',
          slot: 1,
          name: 'OpenDesign AI',
          mark: 'OD',
          url: 'https://go.open-design.ai/?utm_source=affiliate&utm_medium=creator&utm_campaign=affiliate_evergreen&utm_content=aff_097&ref=899f3749b63f4190961a5d37396e860a',
          displayUrl: 'open-design.ai',
          sponsored: true,
          tier: 'platinum',
          badge: '首席赞助',
          badgeEn: 'Platinum',
          tagline: 'AI 驱动的设计与原型工作流平台，助力开发者与创意团队高效构建现代产品界面。',
          taglineEn: 'AI-powered design & prototyping workflow platform helping builders ship modern product interfaces faster.',
          bannerText: 'AI 驱动的设计与原型工作流平台，高效构建现代产品界面',
          bannerTextEn: 'AI-powered design & prototyping workflow platform for modern product UI',
          ctaLabel: '立即体验',
          ctaLabelEn: 'Try Now',
          since: '2026-12',
        },
      ],
      railItems: [],
      communityAssets: {
        wechatGroupQrUrl: MASTER_ORIGIN + '/api/assets/wechat-group-qr',
        wechatGroupQrFallbackUrl: MASTER_ORIGIN + '/images/wechat-group-qr.webp',
        knowledgePlanetQrUrl: MASTER_ORIGIN + '/api/assets/knowledge-planet-qr',
        knowledgePlanetQrFallbackUrl: MASTER_ORIGIN + '/images/knowledge-planet-poster.webp',
        wechatPublicQrUrl: MASTER_ORIGIN + '/api/assets/wechat-public-qr',
        wechatPublicQrFallbackUrl: MASTER_ORIGIN + '/images/wechat-qr.jpg',
        knowledgePlanetUrl: 'https://t.zsxq.com/6T5Eq',
      },
    },
    works: { ok: true, works: [] },
    friends: { ok: true, friends: [] },
  };

  function getBundledFallback(kind) {
    var bundled = global.__MAPLE_PORTAL_FALLBACK__;
    if (bundled && bundled[kind]) return bundled[kind];
    return EMERGENCY_FALLBACK[kind];
  }

  function isSafeUrl(u) {
    return (
      typeof u === 'string' &&
      (/^https?:\/\//i.test(u) || u.charAt(0) === '/' || u.charAt(0) === '#' || u.slice(0, 2) === './')
    );
  }

  function detectLang(explicitLang) {
    if (explicitLang === 'en' || explicitLang === 'zh') return explicitLang;
    try {
      var dl = (document.documentElement.getAttribute('lang') || '').toLowerCase();
      if (dl.indexOf('en') === 0) return 'en';
      if (dl.indexOf('zh') === 0) return 'zh';
      var stored =
        localStorage.getItem('lang') ||
        localStorage.getItem('locale') ||
        localStorage.getItem('scale-os-lang') ||
        '';
      if (stored.toLowerCase().indexOf('en') === 0) return 'en';
    } catch (_) {}
    return 'zh';
  }

  /**
   * Compute a bounded sliding window of carousel dot indices (strictly <= maxDots, default 5).
   * Prevents long announcement/sponsor lists from overflowing the bar with too many dots.
   */
  function computePaginationWindow(activeIndex, total, maxDots) {
    var cap = typeof maxDots === 'number' && maxDots >= 1 ? Math.floor(maxDots) : MAX_CAROUSEL_DOTS;
    if (cap > MAX_CAROUSEL_DOTS) cap = MAX_CAROUSEL_DOTS;
    if (!total || total <= 0) {
      return { indices: [], activeIndex: 0, total: 0, hasPrevWindow: false, hasNextWindow: false };
    }
    var safeActive = ((Math.floor(activeIndex || 0) % total) + total) % total;
    var count = Math.min(total, cap);
    var start = Math.max(0, safeActive - Math.floor(count / 2));
    if (start + count > total) start = Math.max(0, total - count);
    var indices = [];
    for (var i = 0; i < count; i++) {
      indices.push(start + i);
    }
    return {
      indices: indices,
      activeIndex: safeActive,
      total: total,
      hasPrevWindow: start > 0,
      hasNextWindow: start + count < total,
    };
  }

  function validateSponsorsPayload(v) {
    if (!v || typeof v !== 'object') return false;
    var list = Array.isArray(v.sponsors) ? v.sponsors : Array.isArray(v.railItems) ? v.railItems : null;
    if (!list) return false;
    for (var i = 0; i < list.length; i++) {
      var item = list[i];
      if (!item || typeof item.name !== 'string' || !isSafeUrl(item.url)) return false;
    }
    return true;
  }

  function validateWorksPayload(v) {
    if (!v || typeof v !== 'object' || !Array.isArray(v.works) || v.works.length === 0) return false;
    for (var i = 0; i < v.works.length; i++) {
      var w = v.works[i];
      if (!w || typeof w.id !== 'string' || typeof w.name !== 'string' || !isSafeUrl(w.siteUrl)) return false;
    }
    return true;
  }

  function validateFriendsPayload(v) {
    if (!v || typeof v !== 'object' || !Array.isArray(v.friends) || v.friends.length === 0) return false;
    for (var i = 0; i < v.friends.length; i++) {
      var f = v.friends[i];
      if (!f || typeof f.id !== 'string' || typeof f.name !== 'string' || !isSafeUrl(f.url)) return false;
    }
    return true;
  }

  function readCache(key, validate) {
    var mem = memoryCache[key];
    if (mem && mem.schemaVersion === SCHEMA_VERSION && validate(mem.data)) {
      return mem;
    }
    try {
      var raw = global.localStorage && global.localStorage.getItem(key);
      if (!raw) return null;
      var parsed = JSON.parse(raw);
      if (
        parsed &&
        parsed.schemaVersion === SCHEMA_VERSION &&
        typeof parsed.updatedAt === 'number' &&
        validate(parsed.data)
      ) {
        memoryCache[key] = parsed;
        return parsed;
      }
    } catch (_) {}
    return null;
  }

  function writeCache(key, data) {
    var env = { schemaVersion: SCHEMA_VERSION, updatedAt: Date.now(), data: data };
    memoryCache[key] = env;
    try {
      if (global.localStorage) global.localStorage.setItem(key, JSON.stringify(env));
    } catch (_) {}
    return env;
  }

  function fetchJsonWithTimeout(url, timeoutMs) {
    if (inflightMap[url]) return inflightMap[url];
    var task = new Promise(function (resolve, reject) {
      var ctrl = typeof AbortController !== 'undefined' ? new AbortController() : null;
      var settled = false;
      var timer = setTimeout(function () {
        if (!settled) {
          settled = true;
          if (ctrl) {
            try { ctrl.abort(); } catch (_) {}
          }
          reject(new Error('timeout'));
        }
      }, timeoutMs || FETCH_TIMEOUT_MS);

      fetch(url, {
        signal: ctrl ? ctrl.signal : undefined,
        headers: { Accept: 'application/json' },
      })
        .then(function (res) {
          if (!res.ok) throw new Error('HTTP ' + res.status);
          return res.json();
        })
        .then(function (json) {
          if (!settled) {
            settled = true;
            clearTimeout(timer);
            resolve(json);
          }
        })
        .catch(function (err) {
          if (!settled) {
            settled = true;
            clearTimeout(timer);
            reject(err);
          }
        });
    }).then(
      function (val) { delete inflightMap[url]; return val; },
      function (err) { delete inflightMap[url]; throw err; }
    );
    inflightMap[url] = task;
    return task;
  }

  function loadFederatedData(opts) {
    var cacheKey = opts.cacheKey;
    var url = opts.url;
    var fallback = opts.fallback;
    var validate = opts.validate;
    var onUpdate = opts.onUpdate;
    var cached = readCache(cacheKey, validate);
    var isFresh = cached !== null && Date.now() - cached.updatedAt < CACHE_TTL_MS;

    function revalidate() {
      return fetchJsonWithTimeout(url, FETCH_TIMEOUT_MS)
        .then(function (payload) {
          if (!validate(payload)) return null;
          var saved = writeCache(cacheKey, payload);
          var result = { data: saved.data, source: 'live', updatedAt: saved.updatedAt };
          if (typeof onUpdate === 'function') {
            try { onUpdate(result); } catch (_) {}
          }
          return result;
        })
        .catch(function () {
          return null;
        });
    }

    if (cached && isFresh) {
      return Promise.resolve({ data: cached.data, source: 'cache', updatedAt: cached.updatedAt });
    }
    if (cached) {
      revalidate();
      return Promise.resolve({ data: cached.data, source: 'cache', updatedAt: cached.updatedAt });
    }
    return revalidate().then(function (live) {
      if (live) return live;
      return { data: fallback, source: 'fallback', updatedAt: 0 };
    });
  }

  function loadSponsors(onUpdate) {
    return loadFederatedData({
      cacheKey: 'mpk:v2:sponsors:subsite',
      url: MASTER_ORIGIN + '/api/sponsors?surface=subsite',
      fallback: getBundledFallback('sponsors'),
      validate: validateSponsorsPayload,
      onUpdate: onUpdate,
    });
  }

  function loadWorks(onUpdate) {
    return loadFederatedData({
      cacheKey: 'mpk:v2:works',
      url: MASTER_ORIGIN + '/api/works',
      fallback: getBundledFallback('works'),
      validate: validateWorksPayload,
      onUpdate: onUpdate,
    });
  }

  function loadFriends(onUpdate) {
    return loadFederatedData({
      cacheKey: 'mpk:v2:friends',
      url: MASTER_ORIGIN + '/api/friends',
      fallback: getBundledFallback('friends'),
      validate: validateFriendsPayload,
      onUpdate: onUpdate,
    });
  }

  function getCommercialSponsors(payload) {
    var data = payload || getBundledFallback('sponsors');
    var raw = Array.isArray(data.sponsors)
      ? data.sponsors
      : Array.isArray(data.railItems)
        ? data.railItems.filter(function (i) { return i && i.kind !== 'author'; })
        : [];
    return raw.filter(function (s) { return s && s.kind !== 'author' && isSafeUrl(s.url); });
  }

  /**
   * Build deterministic subsite top sponsor carousel slides:
   *   [0] ALWAYS Master Official Site (scale-os.hongmaple.top, sponsored:false, zero ref/utm)
   *   [1..N] Commercial sponsors from Master /api/sponsors?surface=subsite
   *   [N+1] Optional subsite About / Community guide
   *   [N+2] Optional subsite Sponsor page guide (skipped when isSponsorPage=true)
   */
  function buildSubsiteRailSlides(payload, opts) {
    var lang = detectLang(opts && opts.lang);
    var isEn = lang === 'en';
    var data = payload || getBundledFallback('sponsors');
    var slides = [];

    var authorSrc = data.authorSite || EMERGENCY_FALLBACK.sponsors.authorSite;
    var cleanAuthorUrl = (authorSrc.url || MASTER_ORIGIN + '/').split('?')[0];
    slides.push({
      id: 'author-site',
      kind: 'author',
      slot: 0,
      sponsored: false,
      external: true,
      mark: authorSrc.mark || 'HM',
      badge: isEn ? (authorSrc.badgeEn || 'Official Site') : (authorSrc.badge || '主站官网'),
      name: isEn ? (authorSrc.nameEn || 'SCALE OS · Official Site') : (authorSrc.name || '鸿枫 · 主站官网'),
      copy: isEn
        ? (authorSrc.bannerTextEn || authorSrc.taglineEn || 'More works, AI news, blog & software picks')
        : (authorSrc.bannerText || authorSrc.tagline || 'SCALE OS 主站 · 更多作品、AI 资讯、博客与软件推荐'),
      cta: isEn ? (authorSrc.ctaLabelEn || 'Visit Master') : (authorSrc.ctaLabel || '访问主站'),
      href: cleanAuthorUrl,
      displayUrl: authorSrc.displayUrl || 'scale-os.hongmaple.top',
    });

    var commercial = getCommercialSponsors(data);
    for (var i = 0; i < commercial.length; i++) {
      var s = commercial[i];
      slides.push({
        id: s.id || ('partner-' + i),
        kind: 'partner',
        slot: slides.length,
        sponsored: true,
        external: true,
        mark: s.mark || (s.name || 'SP').slice(0, 2).toUpperCase(),
        tier: s.tier || 'partner',
        badge: isEn ? (s.badgeEn || 'Sponsor') : (s.badge || '赞助商'),
        name: isEn ? (s.nameEn || s.name) : s.name,
        copy: isEn
          ? (s.bannerTextEn || s.taglineEn || s.bannerText || s.tagline || '')
          : (s.bannerText || s.tagline || ''),
        cta: isEn ? (s.ctaLabelEn || 'Try Now') : (s.ctaLabel || '立即体验'),
        href: s.url,
        displayUrl: s.displayUrl || '',
      });
    }

    var aboutCfg = opts && opts.aboutGuide;
    if (aboutCfg && aboutCfg.href) {
      slides.push({
        id: 'subsite-about-community',
        kind: 'community',
        slot: slides.length,
        sponsored: false,
        external: /^https?:\/\//i.test(aboutCfg.href),
        mark: '社',
        badge: isEn ? (aboutCfg.badgeEn || 'Community') : (aboutCfg.badge || '社区'),
        name: isEn ? (aboutCfg.nameEn || aboutCfg.name || 'About & Community') : (aboutCfg.name || '关于与社区'),
        copy: isEn ? (aboutCfg.copyEn || aboutCfg.copy || '') : (aboutCfg.copy || ''),
        cta: isEn ? (aboutCfg.ctaEn || 'Community') : (aboutCfg.cta || '关于与社区'),
        href: aboutCfg.href,
        onClick: typeof aboutCfg.onClick === 'function' ? aboutCfg.onClick : null,
      });
    }

    var sponsorCfg = opts && opts.sponsorGuide;
    if (sponsorCfg && sponsorCfg.href && !(opts && opts.isSponsorPage)) {
      slides.push({
        id: 'subsite-sponsor-guide',
        kind: 'recruit',
        slot: slides.length,
        sponsored: false,
        external: /^https?:\/\//i.test(sponsorCfg.href),
        mark: '+',
        badge: isEn ? (sponsorCfg.badgeEn || 'Sponsor') : (sponsorCfg.badge || '赞助支持'),
        name: isEn ? (sponsorCfg.nameEn || sponsorCfg.name || 'Sponsor Slot') : (sponsorCfg.name || '赞助商与伙伴席位'),
        copy: isEn ? (sponsorCfg.copyEn || sponsorCfg.copy || '') : (sponsorCfg.copy || ''),
        cta: isEn ? (sponsorCfg.ctaEn || 'Sponsorship') : (sponsorCfg.cta || '前往赞助页'),
        href: sponsorCfg.href,
        onClick: typeof sponsorCfg.onClick === 'function' ? sponsorCfg.onClick : null,
      });
    }

    return slides;
  }

  function isCurrentWork(work, siteId) {
    if (!work || !siteId) return false;
    var key = String(siteId).toLowerCase();
    var aliases = SUBSITE_SELF_ALIASES[key] || [key];
    var wid = String(work.id || '').toLowerCase();
    var wurl = String(work.siteUrl || '').toLowerCase();
    for (var i = 0; i < aliases.length; i++) {
      var a = aliases[i];
      if (wid === a || wurl.indexOf(a) !== -1) return true;
    }
    return false;
  }

  function filterFriendsForSubsite(payload, siteId) {
    var data = payload || getBundledFallback('friends');
    var list = Array.isArray(data.friends) ? data.friends : [];
    if (!siteId) return list.slice();
    var key = String(siteId).toLowerCase();
    var aliases = SUBSITE_SELF_ALIASES[key] || [key];
    return list.filter(function (f) {
      if (!f || !isSafeUrl(f.url)) return false;
      var fid = String(f.id || '').toLowerCase();
      var furl = String(f.url || '').toLowerCase();
      for (var i = 0; i < aliases.length; i++) {
        var a = aliases[i];
        if (fid === a || furl.indexOf(a) !== -1) return false;
      }
      return true;
    });
  }

  /**
   * Resolve master-first multi-hop resilient QR chains for ALL 3 community QRs:
   * - wechat (WeChat Tech Group)
   * - zsxq (Knowledge Planet)
   * - wechatPublic (WeChat Official Account 「鸿枫技术栈」)
   */
  function resolveCommunityQrUrls(payload, opts) {
    var assets = (payload && payload.communityAssets) || EMERGENCY_FALLBACK.sponsors.communityAssets;
    var localWechat = (opts && opts.localWechatQr) || '';
    var localZsxq = (opts && opts.localZsxqQr) || '';
    var localWechatPublic = (opts && opts.localWechatPublicQr) || '';
    return {
      wechat: [
        assets.wechatGroupQrUrl || (MASTER_ORIGIN + '/api/assets/wechat-group-qr'),
        assets.wechatGroupQrFallbackUrl || (MASTER_ORIGIN + '/images/wechat-group-qr.webp'),
        localWechat,
      ].filter(Boolean),
      zsxq: [
        assets.knowledgePlanetQrUrl || (MASTER_ORIGIN + '/api/assets/knowledge-planet-qr'),
        assets.knowledgePlanetQrFallbackUrl || (MASTER_ORIGIN + '/images/knowledge-planet-poster.webp'),
        localZsxq,
      ].filter(Boolean),
      wechatPublic: [
        assets.wechatPublicQrUrl || (MASTER_ORIGIN + '/api/assets/wechat-public-qr'),
        assets.wechatPublicQrFallbackUrl || (MASTER_ORIGIN + '/images/wechat-qr.jpg'),
        localWechatPublic,
      ].filter(Boolean),
      knowledgePlanetUrl: assets.knowledgePlanetUrl || 'https://t.zsxq.com/6T5Eq',
    };
  }

  function isRemoteUrl(u) {
    return typeof u === 'string' && /^https?:\/\//i.test(u);
  }

  function syncZoomAttr(img, url) {
    if (!img || !url) return;
    try {
      if (typeof img.getAttribute === 'function' && img.getAttribute('data-zoom-src') !== null) {
        img.setAttribute('data-zoom-src', url);
      }
      if (typeof img.closest === 'function') {
        var zoomBtn = img.closest('[data-zoom]');
        if (zoomBtn && typeof zoomBtn.setAttribute === 'function') {
          zoomBtn.setAttribute('data-zoom', url);
        }
      }
    } catch (_) {}
  }

  function setQrSourceTag(img, tag) {
    try {
      if (img && typeof img.setAttribute === 'function') {
        img.setAttribute('data-mpk-qr-source', tag);
      }
    } catch (_) {}
  }

  function bindSequentialImg(img, urls, onSuccess) {
    if (!img || !urls.length) return img;
    var step = 0;
    img.src = urls[0];
    syncZoomAttr(img, urls[0]);
    img.onerror = function () {
      step += 1;
      if (step < urls.length) {
        img.src = urls[step];
        syncZoomAttr(img, urls[step]);
      } else {
        img.onerror = null;
      }
    };
    if (typeof onSuccess === 'function') {
      img.onload = function () {
        if (!img.naturalWidth || img.naturalWidth > 0) {
          try { onSuccess(img.currentSrc || img.src); } catch (_) {}
        }
      };
    }
    return img;
  }

  /**
   * Bind a resilient QR/community image with ZERO-MS instant local display + silent master hot-swap (v2.2.0):
   * - If `chain` includes a release-synced local backup (non-http(s) path), renders it at 0ms so
   *   users never see a blank/broken box while the Master edge function cold-starts.
   * - Silently preloads Master remote URL(s) off-screen via `new Image()`; once decoded
   *   (`naturalWidth > 0`), seamlessly hot-swaps `img.src` & `data-zoom-src` / `[data-zoom]`.
   * - If the local backup itself fails, falls back through the remote chain automatically.
   */
  function bindResilientImg(img, chain, opts) {
    if (!img || !Array.isArray(chain) || chain.length === 0) return img;
    var clean = [];
    for (var i = 0; i < chain.length; i++) {
      if (chain[i] && clean.indexOf(chain[i]) === -1) clean.push(chain[i]);
    }
    if (!clean.length) return img;

    var preferRemoteFirst = Boolean(opts && opts.preferRemoteFirst);
    var probeTimeoutMs = (opts && typeof opts.probeTimeoutMs === 'number' && opts.probeTimeoutMs > 0)
      ? opts.probeTimeoutMs
      : 12000;
    var onUpgrade = opts && typeof opts.onUpgrade === 'function' ? opts.onUpgrade : null;

    var remotes = [];
    var locals = [];
    for (var j = 0; j < clean.length; j++) {
      if (isRemoteUrl(clean[j])) remotes.push(clean[j]);
      else locals.push(clean[j]);
    }

    // Pure remote chain or explicit remote-first override: sequential fallback
    if (preferRemoteFirst || locals.length === 0) {
      setQrSourceTag(img, 'remote-sequential');
      return bindSequentialImg(img, clean);
    }

    // Token prevents stale probes from overwriting a newer bindResilientImg call on the same <img>
    var token = (img._mpkQrToken || 0) + 1;
    img._mpkQrToken = token;

    // 1. Instant 0ms local paint (with fallback to other locals -> remotes if local is missing)
    var fallbackOrder = locals.concat(remotes);
    setQrSourceTag(img, 'local-instant');
    bindSequentialImg(img, fallbackOrder);

    // 2. Silent off-screen background probe of Master URLs -> seamless hot-swap on decode
    if (remotes.length > 0 && typeof global.Image === 'function') {
      var probeIdx = 0;
      var probeNext = function () {
        if (img._mpkQrToken !== token || probeIdx >= remotes.length) return;
        var candidate = remotes[probeIdx++];
        var probe = new global.Image();
        var done = false;
        var timer = typeof setTimeout === 'function'
          ? setTimeout(function () {
              if (!done) {
                done = true;
                probe.onload = null;
                probe.onerror = null;
                probeNext();
              }
            }, probeTimeoutMs)
          : null;

        probe.onload = function () {
          if (done) return;
          done = true;
          if (timer && typeof clearTimeout === 'function') clearTimeout(timer);
          if (img._mpkQrToken !== token) return;
          if (typeof probe.naturalWidth === 'number' && probe.naturalWidth === 0) {
            probeNext();
            return;
          }
          img.onerror = null;
          img.src = candidate;
          syncZoomAttr(img, candidate);
          setQrSourceTag(img, 'master-live');
          if (onUpgrade) {
            try { onUpgrade(candidate, img); } catch (_) {}
          }
        };
        probe.onerror = function () {
          if (done) return;
          done = true;
          if (timer && typeof clearTimeout === 'function') clearTimeout(timer);
          probeNext();
        };
        probe.src = candidate;
      };
      probeNext();
    }

    return img;
  }

  global.MapleDataClient = {
    version: '2.2.0',
    MASTER_ORIGIN: MASTER_ORIGIN,
    RAIL_INTERVAL_MS: RAIL_INTERVAL_MS,
    MAX_CAROUSEL_DOTS: MAX_CAROUSEL_DOTS,
    MASTER_NAV_LINKS: MASTER_NAV_LINKS,
    computePaginationWindow: computePaginationWindow,
    getFallback: getBundledFallback,
    loadSponsors: loadSponsors,
    loadWorks: loadWorks,
    loadFriends: loadFriends,
    getCommercialSponsors: getCommercialSponsors,
    buildSubsiteRailSlides: buildSubsiteRailSlides,
    isCurrentWork: isCurrentWork,
    filterFriendsForSubsite: filterFriendsForSubsite,
    resolveCommunityQrUrls: resolveCommunityQrUrls,
    bindResilientImg: bindResilientImg,
    bindInstantQrImg: bindResilientImg,
  };
})(typeof window !== 'undefined' ? window : globalThis);
