/*!
 * Maple Portal Pure Data & Unified Master-Parity Carousel Client (v2.4.0)
 *
 * Unified v2.4.0 Carousel Standard (aligned 1:1 with Master scale-os Figure 1):
 * - Sponsor Rail (ALWAYS pinned sticky/fixed, solid opaque bg):
 *     Subsite: [Slot 0: Master Official Site (sponsored:false)] + [Slot 1..N: Commercial Sponsors synced with Master]
 *     Master:  [Commercial Sponsors]
 * - Notice Bar (ALWAYS position:relative, non-sticky, scrolls naturally):
 *     Master & Subsite: [Slot 0: Sponsor Entry] -> [Slot 1: Community/About] -> [Slot 2..N: Local Announcements]
 * - Layout: Far-left `<` arrow, centered [Colored Badge] + [Adaptive RTL Marquee] + [Pill CTA] + [<=5 Sliding Dots],
 *     far-right [Counter] + `>` arrow (+ optional `×` ONLY when `dismissible: true` for C-end game/weather apps;
 *     default `dismissible: false` for all official/landing/docs sites).
 * - Unified 3-QR Master Assets (`resolveCommunityQrUrls` + `bindResilientImg` / `bindInstantQrImg`)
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
   * Build deterministic subsite top sponsor carousel slides (v2.4.0):
   *   [0] ALWAYS Master Official Site (scale-os.hongmaple.top, sponsored:false, zero ref/utm)
   *   [1..N] Commercial sponsors synced identically with Master /api/sponsors?surface=subsite
   * (Sponsor Entry & Community/About guides now live at Slot 0 & Slot 1 of `buildSubsiteNoticeSlides`.)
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
        badge: isEn ? (s.badgeEn || 'Sponsor') : (s.badge || '首席赞助'),
        name: isEn ? (s.nameEn || s.name) : s.name,
        copy: isEn
          ? (s.bannerTextEn || s.taglineEn || s.bannerText || s.tagline || '')
          : (s.bannerText || s.tagline || ''),
        cta: isEn ? (s.ctaLabelEn || 'Try Now') : (s.ctaLabel || '立即体验'),
        href: s.url,
        displayUrl: s.displayUrl || '',
      });
    }

    return slides;
  }

  /**
   * Build deterministic notice carousel slides (v2.4.0 unified standard):
   *   [0] 1st slot: Sponsor Entry (sponsorGuide -> default Master /sponsors; skipped only on sponsor page)
   *   [1] 2nd slot: Community / About guide (aboutGuide -> default Master /#content-system)
   *   [2..N] Site-local announcements
   */
  function buildSubsiteNoticeSlides(localItems, opts) {
    var lang = detectLang(opts && opts.lang);
    var isEn = lang === 'en';
    var slides = [];

    var sponsorCfg = (opts && opts.sponsorGuide) || {};
    if (!(opts && opts.isSponsorPage) && sponsorCfg !== false) {
      var spHref = sponsorCfg.href || (MASTER_ORIGIN + '/sponsors');
      slides.push({
        id: 'notice-sponsor-entry',
        kind: 'recruit',
        slot: slides.length,
        sponsored: false,
        external: typeof sponsorCfg.external === 'boolean' ? sponsorCfg.external : /^https?:\/\//i.test(spHref),
        badge: isEn ? (sponsorCfg.badgeEn || 'Sponsor') : (sponsorCfg.badge || '赞助支持'),
        name: isEn ? (sponsorCfg.nameEn || sponsorCfg.name || 'Partner Slot Open') : (sponsorCfg.name || '伙伴位开放中'),
        copy: isEn
          ? (sponsorCfg.copyEn || sponsorCfg.copy || 'Open for quality AI & developer tools — clean fixed placement, transparent disclosure')
          : (sponsorCfg.copy || '面向优质 AI 与开发者产品开放 · 无弹窗贴片、固定展位长期呈现'),
        cta: isEn ? (sponsorCfg.ctaEn || 'Become a Sponsor') : (sponsorCfg.cta || '前往赞助页'),
        href: spHref,
        onClick: typeof sponsorCfg.onClick === 'function' ? sponsorCfg.onClick : null,
      });
    }

    var aboutCfg = (opts && opts.aboutGuide) || {};
    if (aboutCfg !== false) {
      var abHref = aboutCfg.href || (MASTER_ORIGIN + '/#content-system');
      slides.push({
        id: 'notice-community-about',
        kind: 'community',
        slot: slides.length,
        sponsored: false,
        external: typeof aboutCfg.external === 'boolean' ? aboutCfg.external : /^https?:\/\//i.test(abHref),
        badge: isEn ? (aboutCfg.badgeEn || 'Community') : (aboutCfg.badge || '加入社区'),
        name: isEn ? (aboutCfg.nameEn || aboutCfg.name || 'Fenglin Agent Community') : (aboutCfg.name || '枫琳 Agent 社群'),
        copy: isEn
          ? (aboutCfg.copyEn || aboutCfg.copy || 'WeChat group, Knowledge Planet, Official Account & project docs')
          : (aboutCfg.copy || '微信交流群 · 知识星球 · 微信公众号与工程实战讨论'),
        cta: isEn ? (aboutCfg.ctaEn || 'Join Community') : (aboutCfg.cta || '加入社区'),
        href: abHref,
        onClick: typeof aboutCfg.onClick === 'function' ? aboutCfg.onClick : null,
      });
    }

    var list = Array.isArray(localItems) ? localItems : [];
    for (var i = 0; i < list.length; i++) {
      var it = list[i];
      if (!it) continue;
      var href = it.href || it.url || '#';
      var titleText = it.name || it.title || it.text || '';
      var copyText = it.name || it.title ? (it.copy || it.desc || '') : '';
      if (!titleText && !copyText) continue;
      slides.push({
        id: it.id || ('local-notice-' + i),
        kind: 'notice',
        slot: slides.length,
        sponsored: false,
        external: typeof it.external === 'boolean' ? it.external : /^https?:\/\//i.test(href),
        badge: it.badge || it.tag || (isEn ? 'NOTICE' : '公告'),
        name: titleText,
        copy: copyText,
        cta: it.cta || (isEn ? 'Details' : '查看详情'),
        href: href,
        onClick: typeof it.onClick === 'function' ? it.onClick : null,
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

  /* ── v2.3.0 Adaptive Right-to-Left Smart Marquee & Master-Parity Carousel Polish ── */

  /**
   * Pure deterministic right-to-left marquee planner.
   * Only triggers scrolling when `contentWidth - viewportWidth > thresholdPx`.
   */
  function computeMarqueePlan(contentWidth, viewportWidth, opts) {
    var speedPxPerSec = Math.max(16, (opts && typeof opts.speedPxPerSec === 'number') ? opts.speedPxPerSec : 44);
    var leadPauseMs = Math.max(0, (opts && typeof opts.leadPauseMs === 'number') ? opts.leadPauseMs : 1100);
    var tailPauseMs = Math.max(0, (opts && typeof opts.tailPauseMs === 'number') ? opts.tailPauseMs : 900);
    var minHoldMs = Math.max(1500, (opts && typeof opts.minHoldMs === 'number') ? opts.minHoldMs : RAIL_INTERVAL_MS);
    var maxHoldMs = Math.max(minHoldMs, (opts && typeof opts.maxHoldMs === 'number') ? opts.maxHoldMs : 18000);
    var thresholdPx = Math.max(1, (opts && typeof opts.thresholdPx === 'number') ? opts.thresholdPx : 3);

    var cw = typeof contentWidth === 'number' && isFinite(contentWidth) ? contentWidth : 0;
    var vw = typeof viewportWidth === 'number' && isFinite(viewportWidth) ? viewportWidth : 0;
    var rawOverflow = Math.ceil(cw - vw);

    if (vw <= 0 || rawOverflow <= thresholdPx) {
      return {
        shouldScroll: false,
        overflowPx: 0,
        leadPauseMs: 0,
        scrollDurationMs: 0,
        tailPauseMs: 0,
        totalDurationMs: 0,
        recommendedHoldMs: minHoldMs,
      };
    }

    var overflowPx = rawOverflow + 12;
    var maxScrollMs = Math.max(1200, maxHoldMs - leadPauseMs - tailPauseMs - 250);
    var scrollDurationMs = Math.min(maxScrollMs, Math.max(1200, Math.round((overflowPx / speedPxPerSec) * 1000)));
    var totalDurationMs = leadPauseMs + scrollDurationMs + tailPauseMs;
    var recommendedHoldMs = Math.min(maxHoldMs, Math.max(minHoldMs, totalDurationMs + 250));

    return {
      shouldScroll: true,
      overflowPx: overflowPx,
      leadPauseMs: leadPauseMs,
      scrollDurationMs: scrollDurationMs,
      tailPauseMs: tailPauseMs,
      totalDurationMs: totalDurationMs,
      recommendedHoldMs: recommendedHoldMs,
    };
  }

  function isReducedMotionPreferred() {
    try {
      return Boolean(global.matchMedia && global.matchMedia('(prefers-reduced-motion: reduce)').matches);
    } catch (_) {
      return false;
    }
  }

  /**
   * Bind adaptive right-to-left scrolling to a `.mdc-marquee-track` / `.mdc-marquee-inner` pair.
   * Safe no-op when text fits cleanly or `prefers-reduced-motion: reduce` is active.
   */
  function bindSmartMarquee(trackEl, innerEl, opts) {
    if (!trackEl || !innerEl) return null;
    var measure = function () {
      var reduced = isReducedMotionPreferred();
      var baseSpeed = (opts && typeof opts.speedPxPerSec === 'number') ? opts.speedPxPerSec : 44;
      var effectiveOpts = reduced
        ? Object.assign({}, opts || {}, { speedPxPerSec: Math.min(baseSpeed, 36) })
        : opts;
      var vw = trackEl.clientWidth || 0;
      var cw = innerEl.scrollWidth || 0;
      var plan = computeMarqueePlan(cw, vw, effectiveOpts);
      if (plan.shouldScroll) {
        innerEl.style.setProperty('--mdc-shift', '-' + plan.overflowPx + 'px');
        innerEl.style.animationDelay = plan.leadPauseMs + 'ms';
        innerEl.style.animationDuration = plan.scrollDurationMs + 'ms';
        // Restart cleanly on re-measure
        trackEl.classList.remove('is-scrolling');
        void innerEl.offsetWidth;
        trackEl.classList.add('is-scrolling');
      } else {
        trackEl.classList.remove('is-scrolling');
        innerEl.style.removeProperty('--mdc-shift');
        innerEl.style.animationDelay = '';
        innerEl.style.animationDuration = '';
      }
      return plan;
    };
    var initialPlan = measure();
    return { plan: initialPlan, refresh: measure };
  }

  var MDC_STYLE_ID = 'mdc-carousel-v23-style';
  var CAROUSEL_BAR_SELECTOR = [
    '#partner-rail', '.partner-rail', '#ashPartnerRail', '#ms-partner-rail',
    '#mapleOsPartnerRail', '#partnerStrip', '#sponsorRibbon', '#patronStrip',
    '.partner-strip', '.mos-partner-rail', '.sponsor-ribbon',
    '#notice-bar', '.notice-bar', '#ashNoticeBar', '#skillsNoticeBar',
    '#memloomNoticeBar', '#dshNoticeBar', '#magpieNoticeBar', '#msStrikeNoticeBar',
    '#mapleOsNoticeBar', '#ms-local-notice',
  ].join(', ');

  var CAROUSEL_SLIDE_SELECTOR = [
    '.car-slide', '.pr-slide', '.ms-rail-slide', '.mos-rail-slide',
    '.partner-item', '.sponsor-slide', '.patron-strip-link', '.partner-slide',
    '.ln-slide', '.ms-notice-slide',
  ].join(', ');

  var BADGE_MATCH_SELECTOR = [
    '.car-badge', '.pr-badge', '.mos-rail-badge', '.ms-rail-badge',
    '.partner-badge', '.sponsor-ribbon-tag', '.patron-strip-k',
    '.ln-pill', '.ln-tag', '.ms-notice-tag', '.notice-tag',
  ].join(', ');

  var CTA_MATCH_SELECTOR = [
    '.car-cta', '.pr-cta', '.pr-go', '.mos-rail-cta', '.ms-rail-cta',
    '.partner-go', '.partner-cta', '.sponsor-slide-cta', '.patron-strip-arrow',
  ].join(', ');

  function injectUnifiedCarouselStyles(doc) {
    if (!doc || typeof doc.getElementById !== 'function' || typeof doc.createElement !== 'function') return;
    if (doc.getElementById(MDC_STYLE_ID)) return;
    var head = doc.head || doc.documentElement;
    if (!head || typeof head.appendChild !== 'function') return;

    var style = doc.createElement('style');
    style.id = MDC_STYLE_ID;
    style.textContent = [
      '@keyframes mdc-marquee-rtl{from{transform:translate3d(0,0,0)}to{transform:translate3d(var(--mdc-shift,0px),0,0)}}',
      '[data-mdc-carousel="1"] a[data-mdc-slide="1"],[data-mdc-carousel="1"] button[data-mdc-slide="1"]{min-width:0!important;max-width:100%!important;overflow:hidden!important}',
      '.mdc-marquee-track{position:relative;display:inline-flex!important;align-items:center;min-width:0!important;flex:0 1 auto!important;max-width:100%!important;overflow:hidden!important;vertical-align:middle}',
      '.mdc-marquee-track.is-scrolling{justify-content:flex-start!important;mask-image:linear-gradient(90deg,transparent 0,#000 8px,#000 calc(100% - 14px),transparent 100%);-webkit-mask-image:linear-gradient(90deg,transparent 0,#000 8px,#000 calc(100% - 14px),transparent 100%)}',
      '.mdc-marquee-inner{display:inline-flex!important;align-items:center;gap:6px;white-space:nowrap!important;will-change:transform}',
      '.mdc-marquee-track.is-scrolling .mdc-marquee-inner{padding-left:2px;padding-right:12px;animation-name:mdc-marquee-rtl;animation-timing-function:linear;animation-fill-mode:both;animation-iteration-count:1}',
      '[data-mdc-carousel="1"]:hover .mdc-marquee-inner,[data-mdc-carousel="1"]:focus-within .mdc-marquee-inner{animation-play-state:paused!important}',
      '/* Master-parity: un-hide copy inside marquee on narrow viewports so full pitch/notice scrolls cleanly */',
      '.mdc-marquee-inner .car-copy,.mdc-marquee-inner .pr-copy,.mdc-marquee-inner .mos-rail-copy,.mdc-marquee-inner .ms-rail-copy,.mdc-marquee-inner .partner-desc,.mdc-marquee-inner .sponsor-slide-text,.mdc-marquee-inner .patron-strip-text,.mdc-marquee-inner .ln-text,.mdc-marquee-inner .ms-notice-text{display:inline!important;overflow:visible!important;text-overflow:clip!important;white-space:nowrap!important;flex:none!important}',
      '.mdc-marquee-inner .car-name,.mdc-marquee-inner .pr-name,.mdc-marquee-inner .mos-rail-name,.mdc-marquee-inner .ms-rail-name,.mdc-marquee-inner .partner-name,.mdc-marquee-inner .patron-strip-name,.mdc-marquee-inner strong{display:inline!important;overflow:visible!important;text-overflow:clip!important;white-space:nowrap!important;flex:none!important}',
      '.mdc-marquee-sep{opacity:.42;user-select:none;flex:none}',
      '/* Master-parity compact pill CTA stays visible & unclipped on 360px */',
      '[data-mdc-carousel="1"] [data-mdc-cta="1"]{display:inline-flex!important;align-items:center;gap:2px;flex:none!important;white-space:nowrap!important;font-size:10.5px!important;line-height:1.25!important;padding:2px 8px!important;border-radius:999px!important;font-weight:600!important}',
      '[data-mdc-carousel="1"] [data-mdc-badge="1"]{flex:none!important;white-space:nowrap!important;border-radius:5px!important;font-size:10px!important;font-weight:700!important;line-height:1.25!important;padding:2px 6px!important}',
      '@media (max-width:480px){[data-mdc-carousel="1"] [data-mdc-cta="1"]{font-size:10px!important;padding:2px 6px!important}[data-mdc-carousel="1"] [data-mdc-badge="1"]{font-size:9.5px!important;padding:1.5px 5px!important}}',
    ].join('\n');
    head.appendChild(style);
  }

  function isSlideVisuallyActive(slide) {
    if (!slide || slide.hasAttribute('hidden')) return false;
    if (slide.getAttribute('aria-hidden') === 'true') return false;
    try {
      var cs = global.getComputedStyle ? global.getComputedStyle(slide) : null;
      if (cs && (cs.display === 'none' || cs.visibility === 'hidden' || Number(cs.opacity) === 0)) {
        return false;
      }
      var rect = typeof slide.getBoundingClientRect === 'function' ? slide.getBoundingClientRect() : null;
      return Boolean(rect && rect.width > 0 && rect.height > 0);
    } catch (_) {
      return false;
    }
  }

  function wrapSlideForMarquee(slide, doc) {
    if (!slide || !doc || typeof doc.createElement !== 'function') return null;
    slide.setAttribute('data-mdc-slide', '1');
    var existingTrack = typeof slide.querySelector === 'function' ? slide.querySelector('.mdc-marquee-track') : null;
    if (existingTrack) {
      return {
        track: existingTrack,
        inner: existingTrack.querySelector('.mdc-marquee-inner'),
      };
    }

    var children = Array.prototype.slice.call(slide.children || []);
    if (!children.length) return null;

    var badgeEl = null;
    var ctaEl = null;
    var middleEls = [];

    for (var i = 0; i < children.length; i++) {
      var ch = children[i];
      if (!badgeEl && typeof ch.matches === 'function' && ch.matches(BADGE_MATCH_SELECTOR)) {
        badgeEl = ch;
        ch.setAttribute('data-mdc-badge', '1');
      } else if (!ctaEl && typeof ch.matches === 'function' && ch.matches(CTA_MATCH_SELECTOR)) {
        ctaEl = ch;
        ch.setAttribute('data-mdc-cta', '1');
      } else {
        middleEls.push(ch);
      }
    }

    if (!middleEls.length) return null;

    var track = doc.createElement('span');
    track.className = 'mdc-marquee-track';
    var inner = doc.createElement('span');
    inner.className = 'mdc-marquee-inner';

    var firstMiddle = middleEls[0];
    slide.insertBefore(track, firstMiddle);

    for (var m = 0; m < middleEls.length; m++) {
      var node = middleEls[m];
      if (m > 0 && middleEls.length >= 2) {
        var prevTxt = (middleEls[m - 1].textContent || '').trim();
        var curTxt = (node.textContent || '').trim();
        if (prevTxt && curTxt && prevTxt.charAt(prevTxt.length - 1) !== '·' && curTxt.charAt(0) !== '·') {
          var sep = doc.createElement('span');
          sep.className = 'mdc-marquee-sep';
          sep.setAttribute('aria-hidden', 'true');
          sep.textContent = '·';
          inner.appendChild(sep);
        }
      }
      inner.appendChild(node);
    }

    track.appendChild(inner);
    return { track: track, inner: inner };
  }

  var _enhancedBars = typeof WeakSet === 'function' ? new WeakSet() : null;
  var _resizeBound = false;

  /**
   * Auto-enhance all detected subsite sponsor rails & local notice bars with:
   * - Master-parity pill badges & always-visible compact CTAs
   * - Adaptive right-to-left smooth scrolling marquee for overflowing copy/notices
   * - Automatic re-measurement on slide switches, language switches, and viewport resize
   */
  function enhanceSubsiteCarousels(rootDoc) {
    var doc = rootDoc || (typeof document !== 'undefined' ? document : null);
    if (!doc || typeof doc.querySelectorAll !== 'function') return { barsEnhanced: 0, slidesMeasured: 0 };
    // Never touch Master site's native React SponsorTopBanner (which mounts its own <MarqueeText>)
    if (typeof doc.querySelector === 'function' && doc.querySelector('[data-testid="sponsor-top-banner"]')) {
      return { barsEnhanced: 0, slidesMeasured: 0 };
    }

    var bars = doc.querySelectorAll(CAROUSEL_BAR_SELECTOR);
    if (!bars || !bars.length) return { barsEnhanced: 0, slidesMeasured: 0 };

    injectUnifiedCarouselStyles(doc);
    var barsEnhanced = 0;
    var slidesMeasured = 0;

    var refreshBar = function (bar) {
      if (!bar || typeof bar.querySelectorAll !== 'function') return;
      var slides = bar.querySelectorAll(CAROUSEL_SLIDE_SELECTOR);
      for (var s = 0; s < slides.length; s++) {
        var slide = slides[s];
        var wrapped = wrapSlideForMarquee(slide, doc);
        if (!wrapped || !wrapped.track || !wrapped.inner) continue;
        if (isSlideVisuallyActive(slide)) {
          bindSmartMarquee(wrapped.track, wrapped.inner, { minHoldMs: RAIL_INTERVAL_MS });
          slidesMeasured++;
        } else {
          wrapped.track.classList.remove('is-scrolling');
        }
      }
    };

    for (var b = 0; b < bars.length; b++) {
      var bar = bars[b];
      if (!bar || bar.tagName === 'BODY' || bar.tagName === 'HTML') continue;
      if (bar.getAttribute('data-mdc-unified') === '1') continue;
      bar.setAttribute('data-mdc-carousel', '1');
      refreshBar(bar);
      barsEnhanced++;

      if (_enhancedBars && !_enhancedBars.has(bar) && typeof global.MutationObserver === 'function') {
        _enhancedBars.add(bar);
        (function (targetBar) {
          var pendingRaf = 0;
          var schedule = function () {
            if (pendingRaf) return;
            var raf = typeof global.requestAnimationFrame === 'function'
              ? global.requestAnimationFrame
              : function (fn) { return setTimeout(fn, 16); };
            pendingRaf = raf(function () {
              pendingRaf = 0;
              refreshBar(targetBar);
            });
          };
          var obs = new global.MutationObserver(function (mutations) {
            for (var k = 0; k < mutations.length; k++) {
              var mut = mutations[k];
              if (mut.type === 'attributes' && mut.attributeName === 'style') continue;
              if (mut.target && mut.target.classList && (mut.target.classList.contains('mdc-marquee-track') || mut.target.classList.contains('mdc-marquee-inner'))) {
                continue;
              }
              schedule();
              break;
            }
          });
          obs.observe(targetBar, {
            childList: true,
            subtree: true,
            characterData: true,
            attributes: true,
            attributeFilter: ['class', 'hidden', 'aria-hidden'],
          });
          if (typeof global.ResizeObserver === 'function') {
            var ro = new global.ResizeObserver(schedule);
            ro.observe(targetBar);
          }
        })(bar);
      }
    }

    if (!_resizeBound && typeof global.addEventListener === 'function') {
      _resizeBound = true;
      var resizeTimer = 0;
      global.addEventListener('resize', function () {
        if (resizeTimer) clearTimeout(resizeTimer);
        resizeTimer = setTimeout(function () {
          enhanceSubsiteCarousels(doc);
        }, 180);
      }, { passive: true });
    }

    return { barsEnhanced: barsEnhanced, slidesMeasured: slidesMeasured };
  }

  // Auto-boot carousel enhancement immediately (do not wait solely on DOMContentLoaded, which
  // can be stalled by slow third-party `defer` analytics scripts on static subsites).
  if (typeof document !== 'undefined' && typeof setTimeout === 'function') {
    var scheduleAutoEnhance = function () {
      setTimeout(function () { enhanceSubsiteCarousels(document); }, 80);
      setTimeout(function () { enhanceSubsiteCarousels(document); }, 650);
      setTimeout(function () { enhanceSubsiteCarousels(document); }, 2200);
    };
    scheduleAutoEnhance();
    if (document.readyState === 'loading' && typeof document.addEventListener === 'function') {
      document.addEventListener('DOMContentLoaded', scheduleAutoEnhance, { once: true });
    }
  }

  /* ── v2.4.0 Unified Master-Parity Carousel Renderer (1:1 Scale-OS Standard) ── */

  var MDC_UNIFIED_STYLE_ID = 'mdc-unified-carousel-v25-style';

  function escHtmlStr(s) {
    return String(s == null ? '' : s)
      .replace(/&/g, '&amp;')
      .replace(/</g, '&lt;')
      .replace(/>/g, '&gt;')
      .replace(/"/g, '&quot;')
      .replace(/'/g, '&#39;');
  }

  function svgIcon(kind) {
    if (kind === 'author' || kind === 'partner') {
      return '<svg class="mdc-u-ico" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d="M12 3l1.9 5.1L19 10l-5.1 1.9L12 17l-1.9-5.1L5 10l5.1-1.9L12 3z"/></svg>';
    }
    if (kind === 'recruit') {
      return '<svg class="mdc-u-ico" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d="M19 14c1.5-1.5 3-3.2 3-5.5A5.5 5.5 0 0 0 16.5 3c-1.8 0-3 .5-4.5 2-1.5-1.5-2.7-2-4.5-2A5.5 5.5 0 0 0 2 8.5c0 2.3 1.5 4 3 5.5l7 7Z"/></svg>';
    }
    if (kind === 'community') {
      return '<svg class="mdc-u-ico" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d="M16 21v-2a4 4 0 0 0-4-4H6a4 4 0 0 0-4 4v2"/><circle cx="9" cy="7" r="4"/><path d="M22 21v-2a4 4 0 0 0-3-3.87"/><path d="M16 3.13a4 4 0 0 1 0 7.75"/></svg>';
    }
    return '<svg class="mdc-u-ico" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d="M6 8a6 6 0 0 1 12 0c0 7 3 9 3 9H3s3-2 3-9"/><path d="M10.3 21a1.94 1.94 0 0 0 3.4 0"/></svg>';
  }

  function injectUnifiedV25Styles(doc) {
    if (!doc || typeof doc.getElementById !== 'function' || typeof doc.createElement !== 'function') return;
    if (doc.getElementById(MDC_UNIFIED_STYLE_ID)) return;
    var head = doc.head || doc.documentElement;
    if (!head || typeof head.appendChild !== 'function') return;

    var style = doc.createElement('style');
    style.id = MDC_UNIFIED_STYLE_ID;
    style.textContent = [
      '@keyframes mdc-u-marquee{from{transform:translate3d(0,0,0)}to{transform:translate3d(var(--mdc-shift,0px),0,0)}}',
      '@keyframes mdc-u-progress{from{transform:scaleX(0)}to{transform:scaleX(1)}}',
      '@keyframes mdc-u-in{from{opacity:0;transform:translateX(8px)}to{opacity:1;transform:translateX(0)}}',

      /* ── Base bar container — Master SCALE OS default tokens (light) ── */
      '.mdc-u-bar{display:block!important;box-sizing:border-box;width:100%!important;max-width:100%!important;overflow:hidden!important;font-family:var(--mdc-font,-apple-system,BlinkMacSystemFont,"Segoe UI","PingFang SC","Microsoft YaHei",sans-serif);-webkit-font-smoothing:antialiased;--mdc-rail-h:44px;--mdc-notice-h:36px;--mdc-cta-radius:999px;--mdc-badge-radius:5px;--mdc-shadow:0 2px 10px -4px rgba(0,0,0,.14);--mdc-bg-sponsor:#FFF4E4;--mdc-bg-notice:#F7F1E7;--mdc-bd-sponsor:#E5D5BE;--mdc-bd-notice:#E8DFD2;--mdc-fg:#292D2F;--mdc-muted:#4A4E51;--mdc-ctrl:#6B6E70;--mdc-sep:#C8BEB0;--mdc-orange:#C24900;--mdc-orange-bg:rgba(194,73,0,.13);--mdc-orange-bd:rgba(194,73,0,.30);--mdc-orange-fg:#FFFFFF;--mdc-green:#1F4D36;--mdc-green-bg:rgba(31,77,54,.12);--mdc-green-bd:rgba(31,77,54,.26);--mdc-green-fg:#FFFFFF;--mdc-dot:#D4C7B5}',
      /* Default dark fallback ONLY when no site palette is specified (never overrides native subsite palettes) */
      '.mdc-u-bar:not([data-mdc-palette])[data-mdc-theme="dark"],html.dark .mdc-u-bar:not([data-mdc-palette])[data-mdc-theme="auto"],html[data-theme="dark"] .mdc-u-bar:not([data-mdc-palette])[data-mdc-theme="auto"],body.dark .mdc-u-bar:not([data-mdc-palette])[data-mdc-theme="auto"],body[data-theme="dark"] .mdc-u-bar:not([data-mdc-palette])[data-mdc-theme="auto"],body.theme-dark .mdc-u-bar:not([data-mdc-palette])[data-mdc-theme="auto"],[data-color-scheme="dark"] .mdc-u-bar:not([data-mdc-palette])[data-mdc-theme="auto"]{--mdc-bg-sponsor:#1A1511;--mdc-bg-notice:#141311;--mdc-bd-sponsor:rgba(255,255,255,.11);--mdc-bd-notice:rgba(255,255,255,.08);--mdc-fg:#F5F2EC;--mdc-muted:#C4BEB4;--mdc-ctrl:#A39E96;--mdc-sep:rgba(255,255,255,.25);--mdc-orange:#FF8533;--mdc-orange-bg:rgba(255,133,51,.18);--mdc-orange-bd:rgba(255,133,51,.36);--mdc-orange-fg:#0F0E0D;--mdc-green:#9FD8C4;--mdc-green-bg:rgba(159,216,196,.15);--mdc-green-bd:rgba(159,216,196,.30);--mdc-green-fg:#0F0E0D;--mdc-dot:rgba(255,255,255,.25)}',

      /* ═══════════════════════════════════════════════════════════════════════
         10 Native Subsite Theme Palettes — 100% Harmonized with Host CSS Tokens
         (Zero visual clash, live light/dark switch sync via host :root vars)
         ═══════════════════════════════════════════════════════════════════════ */

      /* 1. MapleSky · iOS 26 Liquid Glass Observatory (Dark sky + Daylight frosted glass) */
      '.mdc-u-bar[data-mdc-palette="maplesky"]{--mdc-rail-h:38px;--mdc-notice-h:34px;--mdc-bg-sponsor:var(--ms-fed-bg,rgba(12,19,34,.84));--mdc-bg-notice:var(--ms-fed-surface,rgba(15,23,42,.78));--mdc-bd-sponsor:var(--ms-fed-border,rgba(148,163,184,.22));--mdc-bd-notice:var(--ms-fed-border,rgba(148,163,184,.18));--mdc-fg:var(--ms-fed-fg,#f1f5f9);--mdc-muted:var(--ms-fed-muted,#94a3b8);--mdc-ctrl:var(--ms-fed-muted,#94a3b8);--mdc-sep:rgba(148,163,184,.36);--mdc-orange:var(--ms-fed-accent,#38bdf8);--mdc-orange-bg:var(--ms-fed-accent-soft,rgba(56,189,248,.16));--mdc-orange-bd:var(--ms-fed-border-strong,rgba(56,189,248,.42));--mdc-orange-fg:var(--ms-fed-accent-fg,#082f49);--mdc-green:var(--ms-fed-green,#6ee7b7);--mdc-green-bg:var(--ms-fed-green-soft,rgba(16,185,129,.16));--mdc-green-bd:rgba(110,231,183,.34);--mdc-green-fg:#064e3b;--mdc-dot:rgba(148,163,184,.36);--mdc-shadow:0 6px 20px -8px rgba(2,6,23,.42);backdrop-filter:blur(18px) saturate(150%);-webkit-backdrop-filter:blur(18px) saturate(150%)}',
      ':root[data-ui-theme="daylight"] .mdc-u-bar[data-mdc-palette="maplesky"]{--mdc-bg-sponsor:var(--ms-fed-bg,rgba(248,250,252,.92));--mdc-bg-notice:var(--ms-fed-surface,rgba(255,255,255,.88));--mdc-bd-sponsor:var(--ms-fed-border,rgba(15,23,42,.12));--mdc-bd-notice:var(--ms-fed-border,rgba(15,23,42,.10));--mdc-fg:var(--ms-fed-fg,#0f172a);--mdc-muted:var(--ms-fed-muted,#475569);--mdc-ctrl:var(--ms-fed-muted,#475569);--mdc-sep:rgba(15,23,42,.24);--mdc-orange:var(--ms-fed-accent,#0284c7);--mdc-orange-bg:var(--ms-fed-accent-soft,rgba(2,132,199,.12));--mdc-orange-bd:var(--ms-fed-border-strong,rgba(2,132,199,.34));--mdc-orange-fg:#ffffff;--mdc-green:var(--ms-fed-green,#047857);--mdc-green-bg:var(--ms-fed-green-soft,rgba(4,120,87,.12));--mdc-green-bd:rgba(4,120,87,.28);--mdc-green-fg:#ffffff;--mdc-dot:rgba(15,23,42,.22);--mdc-shadow:0 4px 16px -8px rgba(15,23,42,.14)}',

      /* 2. AI Game Vault · Arsenal Tactical Dark + Acid Lime / Signal Amber (+ Light mode) */
      '.mdc-u-bar[data-mdc-palette="ai-game-vault"]{--mdc-font:var(--font,-apple-system,sans-serif);--mdc-cta-radius:4px;--mdc-badge-radius:3px;--mdc-bg-sponsor:var(--panel-solid,#121609);--mdc-bg-notice:var(--bg-2,#101309);--mdc-bd-sponsor:var(--line-2,rgba(200,220,150,.26));--mdc-bd-notice:var(--line,rgba(200,220,150,.15));--mdc-fg:var(--text,#eef3e2);--mdc-muted:var(--text-dim,#aab79a);--mdc-ctrl:var(--muted,#859378);--mdc-sep:rgba(200,220,150,.28);--mdc-orange:var(--lime,#d4f24a);--mdc-orange-bg:rgba(212,242,74,.14);--mdc-orange-bd:rgba(212,242,74,.38);--mdc-orange-fg:#0b0d09;--mdc-green:var(--cyan,#57e0d0);--mdc-green-bg:rgba(87,224,208,.13);--mdc-green-bd:rgba(87,224,208,.32);--mdc-green-fg:#0b0d09;--mdc-dot:rgba(200,220,150,.28);--mdc-shadow:0 6px 18px -10px rgba(0,0,0,.6)}',
      'body[data-theme="light"] .mdc-u-bar[data-mdc-palette="ai-game-vault"],html[data-theme="light"] .mdc-u-bar[data-mdc-palette="ai-game-vault"]{--mdc-bg-sponsor:#ffffff;--mdc-bg-notice:#eceee1;--mdc-bd-sponsor:rgba(60,80,30,.24);--mdc-bd-notice:rgba(60,80,30,.16);--mdc-fg:#1a2110;--mdc-muted:#46522f;--mdc-ctrl:#6c7857;--mdc-orange:#5a7a00;--mdc-orange-bg:rgba(90,122,0,.12);--mdc-orange-bd:rgba(90,122,0,.32);--mdc-orange-fg:#ffffff;--mdc-green:#0a8f80;--mdc-green-bg:rgba(10,143,128,.12);--mdc-green-bd:rgba(10,143,128,.30);--mdc-green-fg:#ffffff;--mdc-sep:rgba(60,80,30,.28);--mdc-dot:rgba(60,80,30,.24);--mdc-shadow:0 4px 14px -8px rgba(40,50,20,.14)}',

      /* 3. ModelAtlas · Editorial Archive (Warm Paper / Obsidian + Vermilion & Moss) */
      '.mdc-u-bar[data-mdc-palette="model-atlas"]{--mdc-font:var(--font-sans,-apple-system,sans-serif);--mdc-bg-sponsor:var(--surface,#fbf8f1);--mdc-bg-notice:var(--bg,#f3efe5);--mdc-bd-sponsor:var(--line,#d8d1c1);--mdc-bd-notice:var(--line,#d8d1c1);--mdc-fg:var(--text,#141310);--mdc-muted:var(--text-2,#3b3830);--mdc-ctrl:var(--muted,#6e675a);--mdc-sep:var(--line-strong,#b9af9b);--mdc-orange:var(--accent-solid,#b8321c);--mdc-orange-bg:var(--accent-soft,rgba(184,50,28,.10));--mdc-orange-bd:color-mix(in srgb,var(--accent-solid,#b8321c) 32%,transparent);--mdc-orange-fg:var(--on-accent,#fff7ee);--mdc-green:var(--ok,#2c6642);--mdc-green-bg:var(--ok-soft,rgba(44,102,66,.10));--mdc-green-bd:color-mix(in srgb,var(--ok,#2c6642) 30%,transparent);--mdc-green-fg:#ffffff;--mdc-dot:var(--line-strong,#b9af9b);--mdc-shadow:none}',
      ':root[data-theme="dark"] .mdc-u-bar[data-mdc-palette="model-atlas"]{--mdc-green-fg:#0d0d0f}',

      /* 4. Memloom · Loom Archive (Paper & Thread Vermilion · Zero Shadow, Crisp Hairlines) */
      '.mdc-u-bar[data-mdc-palette="memloom"]{--mdc-font:var(--sans,-apple-system,sans-serif);--mdc-cta-radius:3px;--mdc-badge-radius:3px;--mdc-shadow:none;--mdc-bg-sponsor:var(--paper-2,#E8E2D5);--mdc-bg-notice:var(--paper,#F2EEE5);--mdc-bd-sponsor:var(--rule,#CFC7B5);--mdc-bd-notice:var(--rule,#CFC7B5);--mdc-fg:var(--ink,#16130E);--mdc-muted:var(--ink-soft,#4A4438);--mdc-ctrl:var(--ink-soft,#4A4438);--mdc-sep:var(--rule,#CFC7B5);--mdc-orange:var(--thread,#A63D18);--mdc-orange-bg:color-mix(in srgb,var(--thread,#A63D18) 12%,transparent);--mdc-orange-bd:color-mix(in srgb,var(--thread,#A63D18) 32%,transparent);--mdc-orange-fg:#F2EEE5;--mdc-green:var(--ink,#16130E);--mdc-green-bg:color-mix(in srgb,var(--ink,#16130E) 9%,transparent);--mdc-green-bd:var(--rule,#CFC7B5);--mdc-green-fg:var(--paper,#F2EEE5);--mdc-dot:var(--rule,#CFC7B5)}',
      'html[data-theme="dark"] .mdc-u-bar[data-mdc-palette="memloom"]{--mdc-orange-fg:#12100C;--mdc-green:#D4C9B6;--mdc-green-fg:#12100C}',

      /* 5. Maple Skills · Engineering Manual (Warm Paper / Pine Dark + Cinnabar Red) */
      '.mdc-u-bar[data-mdc-palette="skills"]{--mdc-font:var(--sans,-apple-system,sans-serif);--mdc-cta-radius:6px;--mdc-shadow:none;--mdc-bg-sponsor:var(--paper-2,#ece5d5);--mdc-bg-notice:var(--paper,#f4efe3);--mdc-bd-sponsor:var(--line,#cfc6b2);--mdc-bd-notice:var(--line,#cfc6b2);--mdc-fg:var(--ink,#1c2b25);--mdc-muted:var(--ink-soft,#4b5a53);--mdc-ctrl:var(--ink-faint,#7b847e);--mdc-sep:var(--line,#cfc6b2);--mdc-orange:var(--accent,#9f2f21);--mdc-orange-bg:color-mix(in srgb,var(--accent,#9f2f21) 12%,transparent);--mdc-orange-bd:color-mix(in srgb,var(--accent,#9f2f21) 32%,transparent);--mdc-orange-fg:var(--accent-ink,#f9f6ef);--mdc-green:var(--ink,#1c2b25);--mdc-green-bg:color-mix(in srgb,var(--ink,#1c2b25) 9%,transparent);--mdc-green-bd:var(--line,#cfc6b2);--mdc-green-fg:var(--paper,#f4efe3);--mdc-dot:var(--line,#cfc6b2)}',
      ':root[data-theme="dark"] .mdc-u-bar[data-mdc-palette="skills"]{--mdc-green:#9fd8c4;--mdc-green-bg:rgba(159,216,196,.13);--mdc-green-bd:rgba(159,216,196,.30);--mdc-green-fg:#121514}',

      /* 6. DSH Plugin Pack · Deep Teal Field Manual (Default Dark + Light Paper) */
      '.mdc-u-bar[data-mdc-palette="dsh-plugin-pack"]{--mdc-font:var(--font-sans,-apple-system,sans-serif);--mdc-cta-radius:6px;--mdc-shadow:none;--mdc-bg-sponsor:var(--bg-elevated,#16242a);--mdc-bg-notice:var(--bg,#101a1d);--mdc-bd-sponsor:var(--border,rgba(150,190,190,.18));--mdc-bd-notice:var(--border,rgba(150,190,190,.16));--mdc-fg:var(--text,#eaf3f1);--mdc-muted:var(--text-muted,#9fb6b4);--mdc-ctrl:var(--text-subtle,#6d8785);--mdc-sep:var(--border-strong,rgba(150,190,190,.34));--mdc-orange:var(--accent,#2dd4a7);--mdc-orange-bg:var(--accent-soft,rgba(45,212,167,.13));--mdc-orange-bd:color-mix(in srgb,var(--accent,#2dd4a7) 36%,transparent);--mdc-orange-fg:var(--accent-ink,#071c17);--mdc-green:var(--amber,#f5b544);--mdc-green-bg:var(--amber-soft,rgba(245,181,68,.12));--mdc-green-bd:color-mix(in srgb,var(--amber,#f5b544) 32%,transparent);--mdc-green-fg:#071c17;--mdc-dot:var(--border-strong,rgba(150,190,190,.34))}',
      '[data-theme="light"] .mdc-u-bar[data-mdc-palette="dsh-plugin-pack"]{--mdc-green-fg:#ffffff}',

      /* 7. Magpie Plugin Pack · Engineering Graph Manual (Warm Paper / Dark + Petrol Teal & Ochre) */
      '.mdc-u-bar[data-mdc-palette="magpie-plugin-pack"]{--mdc-font:var(--font-sans,-apple-system,sans-serif);--mdc-cta-radius:5px;--mdc-shadow:none;--mdc-bg-sponsor:var(--paper-2,#efeade);--mdc-bg-notice:var(--paper-3,#e8e2d3);--mdc-bd-sponsor:var(--rule,rgba(27,26,21,.16));--mdc-bd-notice:var(--rule,rgba(27,26,21,.16));--mdc-fg:var(--ink,#1b1a15);--mdc-muted:var(--ink-2,#4c493c);--mdc-ctrl:var(--ink-3,#7c7663);--mdc-sep:var(--rule-2,rgba(27,26,21,.32));--mdc-orange:var(--accent,#0e4f57);--mdc-orange-bg:var(--accent-soft,rgba(14,79,87,.09));--mdc-orange-bd:color-mix(in srgb,var(--accent,#0e4f57) 34%,transparent);--mdc-orange-fg:#f4f0e5;--mdc-green:var(--warm,#9a4a12);--mdc-green-bg:var(--warm-soft,rgba(154,74,18,.09));--mdc-green-bd:color-mix(in srgb,var(--warm,#9a4a12) 32%,transparent);--mdc-green-fg:#ffffff;--mdc-dot:var(--rule-2,rgba(27,26,21,.3))}',
      '[data-theme="dark"] .mdc-u-bar[data-mdc-palette="magpie-plugin-pack"]{--mdc-orange-fg:#14140f;--mdc-green-fg:#14140f}',

      /* 8. MapleStrike · Tactical Slate Arena (Dark Slate / Crisp Light + Signal Orange & Cyan) */
      '.mdc-u-bar[data-mdc-palette="maple-strike"]{--mdc-font:var(--font,-apple-system,sans-serif);--mdc-cta-radius:6px;--mdc-bg-sponsor:var(--panel,#111924);--mdc-bg-notice:var(--bg-alt,#0c121b);--mdc-bd-sponsor:var(--border,#1e2b3b);--mdc-bd-notice:var(--border,#1e2b3b);--mdc-fg:var(--text,#eef3f9);--mdc-muted:var(--text-soft,#b8c6d8);--mdc-ctrl:var(--muted,#8296ad);--mdc-sep:var(--border-strong,#2d4057);--mdc-orange:var(--accent,#e07a38);--mdc-orange-bg:color-mix(in srgb,var(--accent,#e07a38) 15%,transparent);--mdc-orange-bd:color-mix(in srgb,var(--accent,#e07a38) 38%,transparent);--mdc-orange-fg:var(--accent-ink,#0e0804);--mdc-green:var(--accent-2,#43d9c3);--mdc-green-bg:color-mix(in srgb,var(--accent-2,#43d9c3) 14%,transparent);--mdc-green-bd:color-mix(in srgb,var(--accent-2,#43d9c3) 34%,transparent);--mdc-green-fg:#081210;--mdc-dot:var(--border-strong,#2d4057);--mdc-shadow:none}',
      'html[data-theme="light"] .mdc-u-bar[data-mdc-palette="maple-strike"]{--mdc-green-fg:#ffffff}',

      /* 9. MapleOS · Obsidian Ceramic Workstation (Dark / Light + Mint Cyan & Indigo) */
      '.mdc-u-bar[data-mdc-palette="maple-os"]{--mdc-font:var(--font,-apple-system,sans-serif);--mdc-cta-radius:6px;--mdc-bg-sponsor:var(--panel,#101823);--mdc-bg-notice:var(--bg-alt,#0b111a);--mdc-bd-sponsor:var(--border,#1d2937);--mdc-bd-notice:var(--border,#1d2937);--mdc-fg:var(--text,#e8eef7);--mdc-muted:var(--text-soft,#b8c6d8);--mdc-ctrl:var(--muted,#8296ad);--mdc-sep:var(--border-strong,#2a3a4d);--mdc-orange:var(--accent,#43d9c3);--mdc-orange-bg:color-mix(in srgb,var(--accent,#43d9c3) 14%,transparent);--mdc-orange-bd:color-mix(in srgb,var(--accent,#43d9c3) 36%,transparent);--mdc-orange-fg:var(--accent-ink,#04120f);--mdc-green:var(--accent-2,#7c9dff);--mdc-green-bg:color-mix(in srgb,var(--accent-2,#7c9dff) 14%,transparent);--mdc-green-bd:color-mix(in srgb,var(--accent-2,#7c9dff) 34%,transparent);--mdc-green-fg:#0b111a;--mdc-dot:var(--border-strong,#2a3a4d);--mdc-shadow:none}',
      'html[data-theme="light"] .mdc-u-bar[data-mdc-palette="maple-os"]{--mdc-green-fg:#ffffff}',

      /* 10. Beacon of Ash · Dark Ash & Ember PBR (+ Light Ash Stone) */
      '.mdc-u-bar[data-mdc-palette="beacon-of-ash"]{--mdc-font:var(--font-sans,-apple-system,sans-serif);--mdc-cta-radius:6px;--mdc-bg-sponsor:var(--panel,#16161c);--mdc-bg-notice:var(--bg-alt,#111115);--mdc-bd-sponsor:var(--border,rgba(255,255,255,.11));--mdc-bd-notice:var(--border,rgba(255,255,255,.09));--mdc-fg:var(--text,#f4f4f5);--mdc-muted:var(--text-soft,#b8b8c2);--mdc-ctrl:var(--muted,#848494);--mdc-sep:rgba(160,160,175,.32);--mdc-orange:var(--ember,#f97316);--mdc-orange-bg:var(--ember-soft,rgba(249,115,22,.14));--mdc-orange-bd:var(--border-strong,rgba(249,115,22,.42));--mdc-orange-fg:var(--ember-ink,#120802);--mdc-green:var(--cryo,#38bdf8);--mdc-green-bg:var(--cryo-soft,rgba(56,189,248,.13));--mdc-green-bd:color-mix(in srgb,var(--cryo,#38bdf8) 34%,transparent);--mdc-green-fg:#082f49;--mdc-dot:rgba(160,160,175,.30);--mdc-shadow:none}',
      'html[data-theme="light"] .mdc-u-bar[data-mdc-palette="beacon-of-ash"]{--mdc-green-fg:#ffffff;--mdc-sep:rgba(24,24,27,.22);--mdc-dot:rgba(24,24,27,.22)}',

      '.mdc-u-bar *{box-sizing:border-box}',
      '.mdc-u-bar[data-mdc-role="sponsor"]{background:var(--mdc-bg-sponsor)!important;border-bottom:1px solid var(--mdc-bd-sponsor)!important;height:var(--mdc-rail-h,44px)!important;min-height:var(--mdc-rail-h,44px)!important;padding:0!important;margin:0!important;box-shadow:var(--mdc-shadow);z-index:45}',
      '.mdc-u-bar[data-mdc-role="sponsor"][data-mdc-sticky="sticky"]{position:sticky!important;top:var(--mdc-top,0px)}',
      '.mdc-u-bar[data-mdc-role="sponsor"][data-mdc-sticky="fixed"]{position:fixed!important;left:0;right:0;top:var(--mdc-top,0px)}',
      '.mdc-u-bar[data-mdc-role="notice"]{position:relative!important;top:auto!important;background:var(--mdc-bg-notice)!important;border-bottom:1px solid var(--mdc-bd-notice)!important;height:var(--mdc-notice-h,36px)!important;min-height:var(--mdc-notice-h,36px)!important;padding:0!important;margin:0!important;z-index:20}',
      '.mdc-u-bar[hidden]{display:none!important}',

      /* 3-column Master layout: far-left < | centered slide + dots | far-right counter + > (+ optional x) */
      '.mdc-u-inner{width:100%;max-width:1440px;height:100%;margin:0 auto;padding:0 6px;display:flex;align-items:center;justify-content:space-between;gap:6px}',
      '@media (min-width:640px){.mdc-u-inner{padding:0 24px;gap:10px}}',
      '@media (min-width:1024px){.mdc-u-inner{padding:0 36px}}',

      '.mdc-u-btn{appearance:none;border:0;background:transparent;color:var(--mdc-ctrl);width:28px;height:28px;padding:0;border-radius:6px;display:inline-flex;align-items:center;justify-content:center;cursor:pointer;flex:none;transition:background .15s,color .15s;line-height:1}',
      '.mdc-u-bar[data-mdc-role="notice"] .mdc-u-btn{width:24px;height:24px}',
      '.mdc-u-btn:hover:not(:disabled){background:rgba(128,128,128,.12);color:var(--mdc-orange)}',
      '.mdc-u-bar[data-mdc-role="notice"] .mdc-u-btn:hover:not(:disabled){color:var(--mdc-green)}',
      '.mdc-u-btn:disabled{opacity:.32;pointer-events:none}',
      '.mdc-u-btn svg{width:15px;height:15px;display:block}',
      '.mdc-u-bar[data-mdc-role="notice"] .mdc-u-btn svg{width:14px;height:14px}',

      '.mdc-u-center{flex:1 1 auto;min-width:0;height:100%;display:flex;align-items:center;justify-content:center;gap:8px;overflow:hidden}',
      '.mdc-u-slide{max-width:100%;min-width:0;display:inline-flex;align-items:center;gap:6px;text-decoration:none!important;color:inherit;white-space:nowrap;overflow:hidden;font-size:12px;line-height:1.2;animation:mdc-u-in 200ms cubic-bezier(.22,1,.36,1) both}',
      '@media (max-width:480px){.mdc-u-slide{font-size:11px;gap:5px}}',

      /* Left colored badge tag */
      '.mdc-u-badge{flex:none;display:inline-flex;align-items:center;gap:4px;padding:2px 7px;border-radius:var(--mdc-badge-radius,5px);font-size:10px;font-weight:700;line-height:1.25;letter-spacing:.01em;white-space:nowrap;border:1px solid var(--mdc-orange-bd);background:var(--mdc-orange-bg);color:var(--mdc-orange)}',
      '.mdc-u-badge.is-green{border-color:var(--mdc-green-bd);background:var(--mdc-green-bg);color:var(--mdc-green)}',
      '.mdc-u-ico{width:11px;height:11px;flex:none;display:inline-block}',
      '@media (max-width:400px){.mdc-u-ico{display:none}.mdc-u-badge{padding:1.5px 5px;font-size:9.5px}}',

      /* Adaptive RTL Marquee track */
      '.mdc-u-track{position:relative;flex:0 1 auto;min-width:0;max-width:100%;display:inline-flex;align-items:center;overflow:hidden}',
      '.mdc-u-track.is-scrolling{justify-content:flex-start;mask-image:linear-gradient(90deg,transparent 0,#000 8px,#000 calc(100% - 14px),transparent 100%);-webkit-mask-image:linear-gradient(90deg,transparent 0,#000 8px,#000 calc(100% - 14px),transparent 100%)}',
      '.mdc-u-m-inner{display:inline-flex;align-items:center;gap:6px;white-space:nowrap;flex:none;will-change:transform}',
      '.mdc-u-track.is-scrolling .mdc-u-m-inner{animation-name:mdc-u-marquee;animation-timing-function:linear;animation-fill-mode:both;animation-iteration-count:1}',
      '.mdc-u-bar:hover .mdc-u-m-inner,.mdc-u-bar:focus-within .mdc-u-m-inner,.mdc-u-bar.is-paused .mdc-u-m-inner{animation-play-state:paused!important}',

      '.mdc-u-name{font-weight:700;color:var(--mdc-fg);transition:color .15s}',
      '.mdc-u-slide:hover .mdc-u-name{color:var(--mdc-orange)}',
      '.mdc-u-bar[data-mdc-role="notice"] .mdc-u-slide:hover .mdc-u-name{color:var(--mdc-green)}',
      '.mdc-u-sep{color:var(--mdc-sep);user-select:none}',
      '.mdc-u-copy{color:var(--mdc-muted);font-weight:400}',

      /* Compact Pill / Chamfered CTA */
      '.mdc-u-cta{flex:none;display:inline-flex;align-items:center;gap:2px;padding:3px 9px;border-radius:var(--mdc-cta-radius,999px);font-size:11px;font-weight:600;line-height:1.15;white-space:nowrap;transition:background .15s,color .15s,border-color .15s,opacity .15s}',
      '.mdc-u-cta.is-solid{background:var(--mdc-orange);color:var(--mdc-orange-fg);border:1px solid transparent}',
      '.mdc-u-slide:hover .mdc-u-cta.is-solid{opacity:.9}',
      '.mdc-u-cta.is-outline-orange{background:transparent;color:var(--mdc-orange);border:1px solid var(--mdc-orange-bd)}',
      '.mdc-u-slide:hover .mdc-u-cta.is-outline-orange{background:var(--mdc-orange);color:var(--mdc-orange-fg)}',
      '.mdc-u-cta.is-outline-green{background:transparent;color:var(--mdc-green);border:1px solid var(--mdc-green-bd)}',
      '.mdc-u-slide:hover .mdc-u-cta.is-outline-green{background:var(--mdc-green);color:var(--mdc-green-fg)}',
      '@media (max-width:480px){.mdc-u-cta{padding:2px 7px;font-size:10px}}',

      /* <= 5 Sliding Dots (visible on >= 768px) */
      '.mdc-u-dots{display:none;align-items:center;gap:4px;margin-left:4px;flex:none}',
      '@media (min-width:768px){.mdc-u-dots{display:inline-flex}}',
      '.mdc-u-dot{appearance:none;border:0;padding:0;height:6px;width:6px;border-radius:999px;background:var(--mdc-dot);cursor:pointer;transition:width .18s,background .18s,opacity .18s}',
      '.mdc-u-dot.is-edge{width:4px;opacity:.65}',
      '.mdc-u-dot.is-active{width:14px;background:var(--mdc-orange)}',
      '.mdc-u-bar[data-mdc-role="notice"] .mdc-u-dot.is-active{background:var(--mdc-green)}',
      '.mdc-u-bar[data-mdc-role="notice"] .mdc-u-dot.is-active.is-orange{background:var(--mdc-orange)}',

      /* Far-right side */
      '.mdc-u-right{flex:none;display:inline-flex;align-items:center;gap:4px}',
      '.mdc-u-count{display:none;font-family:ui-monospace,SFMono-Regular,Menlo,monospace;font-size:10px;color:var(--mdc-ctrl);font-variant-numeric:tabular-nums}',
      '@media (min-width:1024px){.mdc-u-count{display:inline}}',
      '.mdc-u-all{display:none;font-size:11px;font-weight:500;color:var(--mdc-ctrl);text-decoration:none!important;white-space:nowrap;padding:0 4px}',
      '.mdc-u-all:hover{color:var(--mdc-green)}',
      '@media (min-width:640px){.mdc-u-all{display:inline}}',

      /* Optional progress bar (OFF by default to never collide with page reading progress bars) */
      '.mdc-u-prog-wrap{position:absolute;left:0;right:0;bottom:0;height:2px;background:rgba(128,128,128,.12);pointer-events:none}',
      '.mdc-u-prog{height:100%;background:var(--mdc-orange);opacity:.72;transform-origin:left center;animation-name:mdc-u-progress;animation-timing-function:linear;animation-fill-mode:forwards}',
      '.mdc-u-bar:hover .mdc-u-prog,.mdc-u-bar:focus-within .mdc-u-prog,.mdc-u-bar.is-paused .mdc-u-prog{animation-play-state:paused!important}',
      '@media (prefers-reduced-motion:reduce){.mdc-u-slide,.mdc-u-prog{animation:none!important}}',
    ].join('\n');
    head.appendChild(style);
  }

  /**
   * Mount a 1:1 Master-parity unified carousel with native subsite theme harmonization (v2.5.0).
   *
   * @param {HTMLElement} hostEl
   * @param {object} config
   *   - role: 'sponsor' | 'notice'
   *   - slides: Array<{ id, kind, badge, name, copy, cta, href, external, sponsored, onClick }>
   *   - palette: 'scale-os' | 'maplesky' | 'ai-game-vault' | 'model-atlas' | 'memloom' | 'skills'
   *              | 'dsh-plugin-pack' | 'magpie-plugin-pack' | 'maple-strike' | 'maple-os' | 'beacon-of-ash'
   *   - sticky: 'sticky' | 'fixed' | false
   *   - headerSelector: CSS selector for top header to sync `top` offset
   *   - theme: 'auto' | 'light' | 'dark' (default 'auto')
   *   - dismissible: boolean (default FALSE)
   *   - showProgress: boolean (default FALSE — avoids colliding with page scroll reading progress bars)
   *   - onDismiss: optional callback
   *   - minIntervalMs: number
   *   - allLink: optional `{ label, href }`
   *   - lang: 'zh' | 'en'
   */
  function mountUnifiedCarousel(hostEl, config) {
    if (!hostEl || typeof document === 'undefined') return null;
    var cfg = config || {};
    var doc = hostEl.ownerDocument || document;
    injectUnifiedV25Styles(doc);

    if (hostEl._mdcUnifiedCtrl && typeof hostEl._mdcUnifiedCtrl.destroy === 'function') {
      hostEl._mdcUnifiedCtrl.destroy();
    }

    var role = cfg.role === 'notice' ? 'notice' : 'sponsor';
    var stickyMode = role === 'notice'
      ? false
      : (cfg.sticky === 'fixed' ? 'fixed' : cfg.sticky === false ? false : 'sticky');
    var theme = cfg.theme === 'dark' || cfg.theme === 'light' ? cfg.theme : 'auto';
    var palette = typeof cfg.palette === 'string' && cfg.palette.trim() ? cfg.palette.trim().toLowerCase() : '';
    var dismissible = Boolean(cfg.dismissible);
    var showProgress = Boolean(cfg.showProgress);
    var minIntervalMs = typeof cfg.minIntervalMs === 'number' && cfg.minIntervalMs >= 1500
      ? cfg.minIntervalMs
      : (role === 'notice' ? 6000 : RAIL_INTERVAL_MS);

    hostEl.setAttribute('data-mdc-unified', '1');
    hostEl.setAttribute('data-mdc-role', role);
    hostEl.setAttribute('data-mdc-theme', theme);
    if (palette) hostEl.setAttribute('data-mdc-palette', palette);
    else hostEl.removeAttribute('data-mdc-palette');
    if (stickyMode) hostEl.setAttribute('data-mdc-sticky', stickyMode);
    else hostEl.removeAttribute('data-mdc-sticky');
    hostEl.classList.add('mdc-u-bar');
    hostEl.setAttribute('role', 'region');
    hostEl.setAttribute('aria-roledescription', 'carousel');
    if (cfg.ariaLabel) hostEl.setAttribute('aria-label', cfg.ariaLabel);

    var slides = Array.isArray(cfg.slides) ? cfg.slides.slice() : [];
    var idx = 0;
    var epoch = 0;
    var timer = 0;
    var paused = false;
    var destroyed = false;
    var holdMs = minIntervalMs;
    var activeRo = null;

    var syncTopOffset = function () {
      if (!stickyMode || !cfg.headerSelector) return;
      var header = doc.querySelector(cfg.headerSelector);
      if (header) {
        var h = Math.round(header.getBoundingClientRect().height);
        if (h >= 0 && h < 160) hostEl.style.setProperty('--mdc-top', h + 'px');
      }
    };
    syncTopOffset();

    var stopTimer = function () {
      if (timer) {
        clearTimeout(timer);
        timer = 0;
      }
    };

    var scheduleNext = function () {
      stopTimer();
      if (destroyed || paused || hostEl.hidden || doc.hidden || slides.length < 2) return;
      timer = setTimeout(function () {
        idx = (idx + 1) % slides.length;
        epoch += 1;
        paint();
      }, Math.max(minIntervalMs, holdMs));
    };

    var disconnectTrackObserver = function () {
      if (activeRo) {
        try { activeRo.disconnect(); } catch (_) {}
        activeRo = null;
      }
    };

    var measureActiveMarquee = function () {
      if (destroyed || hostEl.hidden) return;
      var track = hostEl.querySelector('.mdc-u-track');
      var inner = hostEl.querySelector('.mdc-u-m-inner');
      var prog = hostEl.querySelector('.mdc-u-prog');
      if (!track || !inner) {
        holdMs = minIntervalMs;
        scheduleNext();
        return;
      }
      var reduced = isReducedMotionPreferred();
      var plan = computeMarqueePlan(inner.scrollWidth, track.clientWidth, {
        minHoldMs: minIntervalMs,
        speedPxPerSec: reduced ? 36 : 44,
      });
      if (plan.shouldScroll) {
        var prevShift = inner.style.getPropertyValue('--mdc-shift');
        var nextShift = '-' + plan.overflowPx + 'px';
        if (prevShift !== nextShift || !track.classList.contains('is-scrolling')) {
          inner.style.setProperty('--mdc-shift', nextShift);
          inner.style.animationDelay = plan.leadPauseMs + 'ms';
          inner.style.animationDuration = plan.scrollDurationMs + 'ms';
          track.classList.remove('is-scrolling');
          void inner.offsetWidth;
          track.classList.add('is-scrolling');
        }
        track.setAttribute('data-marquee-scrolling', 'true');
        holdMs = plan.recommendedHoldMs;
      } else {
        track.classList.remove('is-scrolling');
        track.setAttribute('data-marquee-scrolling', 'false');
        inner.style.removeProperty('--mdc-shift');
        inner.style.animationDelay = '';
        inner.style.animationDuration = '';
        holdMs = minIntervalMs;
      }
      if (prog) {
        prog.style.animationDuration = Math.max(minIntervalMs, holdMs) + 'ms';
      }
      scheduleNext();
    };

    var paint = function () {
      disconnectTrackObserver();
      stopTimer();
      if (destroyed) return;
      if (!slides.length) {
        hostEl.hidden = true;
        return;
      }
      hostEl.hidden = false;
      if (idx < 0 || idx >= slides.length) idx = 0;

      var isEn = detectLang(cfg.lang) === 'en';
      var item = slides[idx];
      var total = slides.length;
      var win = computePaginationWindow(idx, total, MAX_CAROUSEL_DOTS);

      var isGreenBadge = item.kind === 'community' || item.kind === 'notice';
      var ctaCls = role === 'sponsor'
        ? 'mdc-u-cta is-solid'
        : (item.kind === 'recruit' ? 'mdc-u-cta is-outline-orange' : 'mdc-u-cta is-outline-green');
      var ctaArrow = item.external ? '&#8599;' : '&#8594;';
      var extAttrs = item.external
        ? (' target="_blank" rel="' + (item.sponsored ? 'noopener noreferrer sponsored' : 'noopener noreferrer') + '"')
        : '';

      var dotsHtml = total > 1
        ? ('<div class="mdc-u-dots" role="tablist" aria-label="' + (isEn ? 'Switch slide' : '切换轮播') + '">' +
            win.indices.map(function (dotIdx, pos) {
              var isEdge = (pos === 0 && win.hasPrevWindow) || (pos === win.indices.length - 1 && win.hasNextWindow);
              var isOrangeDot = slides[dotIdx] && slides[dotIdx].kind === 'recruit';
              return '<button type="button" class="mdc-u-dot' +
                (dotIdx === idx ? ' is-active' : '') +
                (isEdge ? ' is-edge' : '') +
                (isOrangeDot ? ' is-orange' : '') +
                '" data-mdc-dot="' + dotIdx + '" role="tab" aria-selected="' + String(dotIdx === idx) +
                '" aria-label="' + escHtmlStr(slides[dotIdx].name || ('Slide ' + (dotIdx + 1))) + '"></button>';
            }).join('') +
          '</div>')
        : '';

      var allLinkHtml = (cfg.allLink && cfg.allLink.href)
        ? ('<a class="mdc-u-all" href="' + escHtmlStr(cfg.allLink.href) + '"' +
            (/^https?:\/\//i.test(cfg.allLink.href) ? ' target="_blank" rel="noopener noreferrer"' : '') +
            '>' + escHtmlStr(cfg.allLink.label || (isEn ? 'All' : '全部公告')) + '</a>')
        : '';

      var closeBtnHtml = dismissible
        ? ('<button type="button" class="mdc-u-btn" data-mdc-close aria-label="' + (isEn ? 'Temporarily hide' : '暂时收起') + '" title="' + (isEn ? 'Hide temporarily (restores on reload)' : '暂时收起（刷新自动恢复）') + '">' +
            '<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d="M18 6 6 18"/><path d="m6 6 12 12"/></svg>' +
          '</button>')
        : '';

      var progHtml = (showProgress && role === 'sponsor' && total > 1)
        ? ('<div class="mdc-u-prog-wrap" aria-hidden="true"><div class="mdc-u-prog" style="animation-duration:' + minIntervalMs + 'ms"></div></div>')
        : '';

      hostEl.innerHTML =
        '<div class="mdc-u-inner">' +
          '<button type="button" class="mdc-u-btn" data-mdc-prev' + (total < 2 ? ' disabled' : '') + ' aria-label="' + (isEn ? 'Previous' : '上一条') + '" title="' + (isEn ? 'Previous' : '上一条') + '">' +
            '<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d="m15 18-6-6 6-6"/></svg>' +
          '</button>' +
          '<div class="mdc-u-center">' +
            '<a class="mdc-u-slide" href="' + escHtmlStr(item.href || '#') + '"' + extAttrs + ' data-mdc-active-link="1" data-kind="' + escHtmlStr(item.kind || '') + '">' +
              '<span class="mdc-u-badge' + (isGreenBadge ? ' is-green' : '') + '">' + svgIcon(item.kind) + '<span>' + escHtmlStr(item.badge || '') + '</span></span>' +
              '<span class="mdc-u-track" data-marquee-scrolling="false">' +
                '<span class="mdc-u-m-inner">' +
                  '<span class="mdc-u-name">' + escHtmlStr(item.name || '') + '</span>' +
                  (item.copy ? ('<span class="mdc-u-sep" aria-hidden="true">·</span><span class="mdc-u-copy">' + escHtmlStr(item.copy) + '</span>') : '') +
                '</span>' +
              '</span>' +
              (item.cta ? ('<span class="' + ctaCls + '"><span>' + escHtmlStr(item.cta) + '</span><span aria-hidden="true">' + ctaArrow + '</span></span>') : '') +
            '</a>' +
            dotsHtml +
          '</div>' +
          '<div class="mdc-u-right">' +
            (total > 1 ? ('<span class="mdc-u-count" aria-hidden="true">' + (idx + 1) + '/' + total + '</span>') : '') +
            allLinkHtml +
            '<button type="button" class="mdc-u-btn" data-mdc-next' + (total < 2 ? ' disabled' : '') + ' aria-label="' + (isEn ? 'Next' : '下一条') + '" title="' + (isEn ? 'Next' : '下一条') + '">' +
              '<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d="m9 18 6-6-6-6"/></svg>' +
            '</button>' +
            closeBtnHtml +
          '</div>' +
        '</div>' +
        progHtml;

      var prevEl = hostEl.querySelector('[data-mdc-prev]');
      var nextEl = hostEl.querySelector('[data-mdc-next]');
      var closeEl = hostEl.querySelector('[data-mdc-close]');
      var linkEl = hostEl.querySelector('[data-mdc-active-link]');

      if (prevEl) prevEl.addEventListener('click', function () { step(-1); });
      if (nextEl) nextEl.addEventListener('click', function () { step(1); });
      if (closeEl && dismissible) {
        closeEl.addEventListener('click', function () {
          stopTimer();
          disconnectTrackObserver();
          hostEl.hidden = true;
          if (typeof cfg.onDismiss === 'function') {
            try { cfg.onDismiss(); } catch (_) {}
          }
        });
      }
      if (linkEl && typeof item.onClick === 'function') {
        linkEl.addEventListener('click', function (e) {
          item.onClick(e, item);
        });
      }
      hostEl.querySelectorAll('[data-mdc-dot]').forEach(function (dot) {
        dot.addEventListener('click', function () {
          var nextIdx = Number(dot.getAttribute('data-mdc-dot'));
          if (Number.isFinite(nextIdx) && nextIdx !== idx) {
            idx = nextIdx;
            epoch += 1;
            paint();
          }
        });
      });

      var raf = typeof global.requestAnimationFrame === 'function'
        ? global.requestAnimationFrame
        : function (fn) { return setTimeout(fn, 16); };
      raf(measureActiveMarquee);
      setTimeout(measureActiveMarquee, 180);

      if (typeof global.ResizeObserver === 'function') {
        var tr = hostEl.querySelector('.mdc-u-track');
        var inn = hostEl.querySelector('.mdc-u-m-inner');
        if (tr && inn) {
          activeRo = new global.ResizeObserver(function () { measureActiveMarquee(); });
          activeRo.observe(tr);
          activeRo.observe(inn);
        }
      }
    };

    var step = function (delta) {
      if (slides.length < 2) return;
      idx = (idx + delta + slides.length) % slides.length;
      epoch += 1;
      paint();
    };

    var onEnter = function () { paused = true; hostEl.classList.add('is-paused'); stopTimer(); };
    var onLeave = function () { paused = false; hostEl.classList.remove('is-paused'); scheduleNext(); };
    var onFocusOut = function (e) {
      if (!hostEl.contains(e.relatedTarget)) onLeave();
    };
    var onKeyDown = function (e) {
      if (e.key === 'ArrowLeft') { e.preventDefault(); step(-1); }
      else if (e.key === 'ArrowRight') { e.preventDefault(); step(1); }
    };
    var touchX = null;
    var onTouchStart = function (e) { touchX = e.touches && e.touches[0] ? e.touches[0].clientX : null; };
    var onTouchEnd = function (e) {
      if (touchX == null) return;
      var endX = e.changedTouches && e.changedTouches[0] ? e.changedTouches[0].clientX : touchX;
      var dx = endX - touchX;
      touchX = null;
      if (Math.abs(dx) >= 36) step(dx < 0 ? 1 : -1);
    };
    var onVis = function () {
      if (doc.hidden) { stopTimer(); hostEl.classList.add('is-paused'); }
      else if (!paused) { hostEl.classList.remove('is-paused'); scheduleNext(); }
    };
    var onResize = function () { syncTopOffset(); measureActiveMarquee(); };

    hostEl.addEventListener('pointerenter', onEnter);
    hostEl.addEventListener('pointerleave', onLeave);
    hostEl.addEventListener('focusin', onEnter);
    hostEl.addEventListener('focusout', onFocusOut);
    hostEl.addEventListener('keydown', onKeyDown);
    hostEl.addEventListener('touchstart', onTouchStart, { passive: true });
    hostEl.addEventListener('touchend', onTouchEnd, { passive: true });
    doc.addEventListener('visibilitychange', onVis);
    if (typeof global.addEventListener === 'function') {
      global.addEventListener('resize', onResize, { passive: true });
    }

    paint();

    var ctrl = {
      update: function (nextSlides, nextCfg) {
        if (nextCfg) {
          if (nextCfg.lang) cfg.lang = nextCfg.lang;
          if (nextCfg.allLink !== undefined) cfg.allLink = nextCfg.allLink;
          if (nextCfg.palette) {
            palette = String(nextCfg.palette).trim().toLowerCase();
            hostEl.setAttribute('data-mdc-palette', palette);
          }
          if (nextCfg.theme) {
            theme = nextCfg.theme;
            hostEl.setAttribute('data-mdc-theme', theme);
          }
        }
        slides = Array.isArray(nextSlides) ? nextSlides.slice() : [];
        if (idx >= slides.length) idx = 0;
        epoch += 1;
        paint();
      },
      show: function () {
        hostEl.hidden = false;
        paint();
      },
      step: step,
      destroy: function () {
        destroyed = true;
        stopTimer();
        disconnectTrackObserver();
        hostEl.removeEventListener('pointerenter', onEnter);
        hostEl.removeEventListener('pointerleave', onLeave);
        hostEl.removeEventListener('focusin', onEnter);
        hostEl.removeEventListener('focusout', onFocusOut);
        hostEl.removeEventListener('keydown', onKeyDown);
        hostEl.removeEventListener('touchstart', onTouchStart);
        hostEl.removeEventListener('touchend', onTouchEnd);
        doc.removeEventListener('visibilitychange', onVis);
        if (typeof global.removeEventListener === 'function') {
          global.removeEventListener('resize', onResize);
        }
      },
    };
    hostEl._mdcUnifiedCtrl = ctrl;
    return ctrl;
  }

  global.MapleDataClient = {
    version: '2.5.0',
    MASTER_ORIGIN: MASTER_ORIGIN,
    RAIL_INTERVAL_MS: RAIL_INTERVAL_MS,
    MAX_CAROUSEL_DOTS: MAX_CAROUSEL_DOTS,
    MASTER_NAV_LINKS: MASTER_NAV_LINKS,
    computePaginationWindow: computePaginationWindow,
    computeMarqueePlan: computeMarqueePlan,
    bindSmartMarquee: bindSmartMarquee,
    enhanceSubsiteCarousels: enhanceSubsiteCarousels,
    mountUnifiedCarousel: mountUnifiedCarousel,
    getFallback: getBundledFallback,
    loadSponsors: loadSponsors,
    loadWorks: loadWorks,
    loadFriends: loadFriends,
    getCommercialSponsors: getCommercialSponsors,
    buildSubsiteRailSlides: buildSubsiteRailSlides,
    buildSubsiteNoticeSlides: buildSubsiteNoticeSlides,
    isCurrentWork: isCurrentWork,
    filterFriendsForSubsite: filterFriendsForSubsite,
    resolveCommunityQrUrls: resolveCommunityQrUrls,
    bindResilientImg: bindResilientImg,
    bindInstantQrImg: bindResilientImg,
  };
})(typeof window !== 'undefined' ? window : globalThis);
