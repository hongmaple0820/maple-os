/* MapleOS — Obsidian/Ceramic Native Portal Federation (v2.1 · Pure Data Layer)
 * - Unified Carousel Standard: Left/Right Arrows + <=5 Sliding Window Dots + Centered Copy + Session Temp Dismiss
 * - Consumes ONLY Master SCALE OS pure data (Sponsors, Works Matrix, Friends, 3 Community QRs)
 * - Announcements are 100% MapleOS-local non-sticky rotating notices (never from master)
 */
(function () {
  'use strict'

  const MASTER_ORIGIN = 'https://scale-os.hongmaple.top'
  const RAIL_INTERVAL_MS = 4500
  const NOTICE_INTERVAL_MS = 5500
  const MAX_DOTS = 5

  function isZh() {
    const l = (document.documentElement.lang || '').toLowerCase()
    return l.indexOf('zh') === 0
  }

  function esc(s) {
    return String(s == null ? '' : s)
      .replace(/&/g, '&amp;').replace(/</g, '&lt;').replace(/>/g, '&gt;')
      .replace(/"/g, '&quot;').replace(/'/g, '&#39;')
  }

  function computeDots(mdc, active, total) {
    if (mdc && typeof mdc.computePaginationWindow === 'function') {
      return mdc.computePaginationWindow(active, total, MAX_DOTS)
    }
    const count = Math.min(total, MAX_DOTS)
    let start = Math.max(0, active - Math.floor(count / 2))
    if (start + count > total) start = Math.max(0, total - count)
    const indices = []
    for (let i = 0; i < count; i++) indices.push(start + i)
    return { indices, hasPrevWindow: start > 0, hasNextWindow: start + count < total }
  }

  function renderDotsHtml(mdc, active, total, labels, attrName, wrapCls, dotCls) {
    if (total < 2) return ''
    const win = computeDots(mdc, active, total)
    return '<div class="' + wrapCls + '" role="tablist">' +
      win.indices.map((dotIdx, pos) => {
        const isEdge = (pos === 0 && win.hasPrevWindow) || (pos === win.indices.length - 1 && win.hasNextWindow)
        return '<button type="button" class="' + dotCls + (dotIdx === active ? ' is-active' : '') + (isEdge ? ' is-edge' : '') +
          '" ' + attrName + '="' + dotIdx + '" role="tab" aria-selected="' + String(dotIdx === active) + '" aria-label="' + esc(labels[dotIdx] || ('Slide ' + (dotIdx + 1))) + '"></button>'
      }).join('') +
    '</div>'
  }

  function initMasterNavDropdown() {
    const wrap = document.getElementById('masterNavMore')
    const btn = document.getElementById('masterNavBtn')
    const menu = document.getElementById('masterNavMenu')
    if (!wrap || !btn || !menu) return
    const setOpen = (open) => {
      menu.hidden = !open
      btn.setAttribute('aria-expanded', open ? 'true' : 'false')
    }
    btn.addEventListener('click', (e) => { e.stopPropagation(); setOpen(menu.hidden) })
    document.addEventListener('click', (e) => { if (!menu.hidden && !wrap.contains(e.target)) setOpen(false) })
    document.addEventListener('keydown', (e) => { if (e.key === 'Escape' && !menu.hidden) { setOpen(false); btn.focus() } })
  }

  function mountPartnerRail(mdc) {
    const rail = document.getElementById('mapleOsPartnerRail')
    if (!rail) return null
    try { if (sessionStorage.getItem('mapleos:rail:closed') === '1') { rail.hidden = true; return null } } catch (_) {}

    const header = document.querySelector('.site-header')
    const syncTop = () => {
      if (header) rail.style.top = Math.round(header.getBoundingClientRect().height) + 'px'
    }
    syncTop()
    window.addEventListener('resize', syncTop, { passive: true })

    const motionQ = window.matchMedia ? window.matchMedia('(prefers-reduced-motion: reduce)') : null
    const applyMotion = () => rail.classList.toggle('is-instant', Boolean(motionQ && motionQ.matches))
    applyMotion()
    if (motionQ && motionQ.addEventListener) motionQ.addEventListener('change', applyMotion)

    let builtSlides = []
    let idx = 0
    let timer = 0
    let lastData = null

    const stop = () => { if (timer) { clearInterval(timer); timer = 0 } }
    const paint = () => {
      if (!builtSlides.length || rail.hidden) return
      if (idx < 0 || idx >= builtSlides.length) idx = 0
      const zh = isZh()
      const labels = builtSlides.map((s) => s.name)

      rail.innerHTML =
        '<div class="wrap mos-rail-inner">' +
          '<div class="mos-rail-side">' +
            '<span class="mos-rail-tag">' + (zh ? '主站与伙伴' : 'PARTNERS') + '</span>' +
            (builtSlides.length > 1 ? '<button type="button" class="mos-rail-nav" data-pr-prev aria-label="' + (zh ? '上一条' : 'Previous') + '">&#8249;</button>' : '') +
          '</div>' +
          '<div class="mos-rail-viewport">' +
            builtSlides.map((item, k) => {
              const ext = item.external ? (' target="_blank" rel="' + (item.sponsored ? 'sponsored noopener noreferrer' : 'noopener noreferrer') + '"') : ''
              const badgeCls = item.kind === 'author' ? 'mos-rail-badge is-author' : 'mos-rail-badge'
              return '<a class="mos-rail-slide' + (k === idx ? ' is-active' : '') + '" aria-hidden="' + String(k !== idx) + '"' + (k === idx ? '' : ' tabindex="-1"') + ' href="' + esc(item.href) + '"' + ext + '>' +
                '<span class="' + badgeCls + '">' + esc(item.badge) + '</span>' +
                '<span class="mos-rail-name">' + esc(item.name) + '</span>' +
                '<span class="mos-rail-copy">' + esc(item.copy) + '</span>' +
                '<span class="mos-rail-cta">' + esc(item.cta) + ' ↗</span>' +
              '</a>'
            }).join('') +
          '</div>' +
          '<div class="mos-rail-side">' +
            renderDotsHtml(mdc, idx, builtSlides.length, labels, 'data-pr-dot', 'mos-dots', 'mos-dot') +
            (builtSlides.length > 1 ? '<button type="button" class="mos-rail-nav" data-pr-next aria-label="' + (zh ? '下一条' : 'Next') + '">&#8250;</button>' : '') +
            '<button type="button" class="mos-rail-close" data-pr-close aria-label="' + (zh ? '关闭' : 'Close') + '">×</button>' +
          '</div>' +
        '</div>'

      const pBtn = rail.querySelector('[data-pr-prev]')
      const nBtn = rail.querySelector('[data-pr-next]')
      const cBtn = rail.querySelector('[data-pr-close]')
      if (pBtn) pBtn.addEventListener('click', () => step(-1))
      if (nBtn) nBtn.addEventListener('click', () => step(1))
      if (cBtn) cBtn.addEventListener('click', () => {
        stop()
        rail.hidden = true
        try { sessionStorage.setItem('mapleos:rail:closed', '1') } catch (_) {}
      })
      rail.querySelectorAll('[data-pr-dot]').forEach((dot) => {
        dot.addEventListener('click', () => {
          const next = Number(dot.getAttribute('data-pr-dot'))
          if (Number.isFinite(next)) { idx = next; paint(); start() }
        })
      })
    }

    const start = () => {
      stop()
      if (builtSlides.length < 2 || rail.hidden || document.hidden) return
      timer = window.setInterval(() => { idx = (idx + 1) % builtSlides.length; paint() }, RAIL_INTERVAL_MS)
    }
    const step = (d) => {
      if (builtSlides.length < 2) return
      idx = (idx + d + builtSlides.length) % builtSlides.length
      paint()
      start()
    }

    const render = (payload) => {
      if (!payload) return
      lastData = payload
      const zh = isZh()
      builtSlides = mdc.buildSubsiteRailSlides(payload, {
        siteId: 'maple-os',
        siteName: 'MapleOS',
        lang: zh ? 'zh' : 'en',
        aboutGuide: {
          href: '#community',
          name: 'MapleOS · 社区与关于',
          nameEn: 'MapleOS · About & Community',
          copy: '加入微信技术交流群与知识星球，交流多 Agent 指挥工作站与路线图',
          copyEn: 'Join WeChat group, Knowledge Planet & explore MapleOS roadmap',
          cta: '关于与社区',
          ctaEn: 'Community',
        },
        sponsorGuide: {
          href: '#sponsors',
          name: '赞助商与伙伴席位',
          nameEn: 'Sponsor & Partner Slot',
          copy: '付费或分成合作 · 面向优质 AI 与开发者产品开放，查看赞助区',
          copyEn: 'Paid or revenue-share placement for AI & developer products',
          cta: '查看赞助区',
          ctaEn: 'Sponsors',
        },
      }) || []
      if (!builtSlides.length) return
      idx = 0
      paint()
      start()
    }

    rail.addEventListener('pointerenter', stop)
    rail.addEventListener('pointerleave', start)
    rail.addEventListener('focusin', stop)
    rail.addEventListener('focusout', start)
    rail.addEventListener('keydown', (e) => {
      if (e.key === 'ArrowLeft') { e.preventDefault(); step(-1) }
      else if (e.key === 'ArrowRight') { e.preventDefault(); step(1) }
    })
    let touchX = null
    rail.addEventListener('touchstart', (e) => { touchX = e.touches && e.touches[0] ? e.touches[0].clientX : null }, { passive: true })
    rail.addEventListener('touchend', (e) => {
      if (touchX == null) return
      const dx = (e.changedTouches && e.changedTouches[0] ? e.changedTouches[0].clientX : touchX) - touchX
      touchX = null
      if (Math.abs(dx) >= 36) step(dx < 0 ? 1 : -1)
    }, { passive: true })
    document.addEventListener('visibilitychange', () => (document.hidden ? stop() : start()))

    return { render, rerender: () => { if (lastData) render(lastData) } }
  }

  function mountLocalNotice(mdc) {
    const host = document.getElementById('mapleOsNoticeBar')
    if (!host) return null
    try { if (sessionStorage.getItem('mapleos:notice:closed') === '1') { host.hidden = true; return null } } catch (_) {}

    let timer = 0
    let idx = 0
    let items = []
    const stop = () => { if (timer) { clearInterval(timer); timer = 0 } }

    const buildItems = () => {
      const zh = isZh()
      return [
        {
          tag: 'v3.0.0',
          text: zh
            ? 'MapleOS v3.0.0 主线已落地：15 个纯 Rust Crate 微内核、Tauri 2 桌面端、原生 MCP 网关与多桌宠离线语音。'
            : 'MapleOS v3.0.0 mainline: 15 pure-Rust crates, Tauri 2 desktop, native MCP gateway & offline multi-pet voice.',
          href: '#features',
        },
        {
          tag: zh ? '多端联动' : 'MESH',
          text: zh
            ? '支持 Tailscale / 局域网 Pinned-TLS Ed25519 多机互联、Android 悬浮桌宠伴侣与企微/飞书/钉钉/QQ 审批。'
            : 'Pinned-TLS Ed25519 multi-PC mesh, Android Companion floating pet & WeCom/Feishu/DingTalk/QQ approvals.',
          href: '#workspace',
        },
        {
          tag: zh ? '真值门禁' : 'HONESTY',
          text: zh
            ? '严格真值诚实性与零密钥干涉：绝不触碰用户模型 API Key 与供应商配置，支持 AGPL 洁净室隔离。'
            : 'Strict truth honesty & zero provider interference — never touches your API keys or vendor configs.',
          href: '#install',
        },
        {
          tag: zh ? '工作台' : 'T3 LAB',
          text: zh
            ? '惰性 T3 工作台空闲零内存：按需拉起 Git Worktree、回合快照、行级 Diff 与原生 PTY 终端。'
            : 'Lazy T3 Workbench (0.0 MB idle): on-demand Git Worktrees, turn checkpoints, diffs & native PTY streaming.',
          href: '#workspace',
        },
        {
          tag: 'SDK v2',
          text: zh
            ? '开放 @magpie-deck/plugin-sdk 与 PetPack v1 声明式桌宠规范，支持最小权限沙箱扩展。'
            : 'Open @magpie-deck/plugin-sdk & PetPack v1 declarative pet format with sandboxed plugin host.',
          href: './PLUGIN-SDK.md',
        },
      ]
    }

    const paint = () => {
      if (!items.length || host.hidden) return
      if (idx < 0 || idx >= items.length) idx = 0
      const zh = isZh()
      const labels = items.map((i) => i.tag)

      host.innerHTML =
        '<div class="wrap ln-inner">' +
          '<div class="ln-side">' +
            '<span class="ln-pill">' + (zh ? '站内公告' : 'NOTICE') + '</span>' +
            (items.length > 1 ? '<button type="button" class="ln-ctrl" data-ln-prev aria-label="' + (zh ? '上一条公告' : 'Previous notice') + '">&#8249;</button>' : '') +
          '</div>' +
          '<div class="ln-viewport" role="status" aria-live="polite">' +
            items.map((it, k) =>
              '<a class="ln-slide' + (k === idx ? ' is-active' : '') + '" aria-hidden="' + String(k !== idx) + '"' + (k === idx ? '' : ' tabindex="-1"') + ' href="' + esc(it.href) + '">' +
                '<span class="ln-tag">[' + esc(it.tag) + ']</span>' +
                '<span class="ln-text">' + esc(it.text) + '</span>' +
              '</a>'
            ).join('') +
          '</div>' +
          '<div class="ln-side">' +
            renderDotsHtml(mdc, idx, items.length, labels, 'data-ln-dot', 'ln-dots', 'ln-dot') +
            (items.length > 1 ? '<button type="button" class="ln-ctrl" data-ln-next aria-label="' + (zh ? '下一条公告' : 'Next notice') + '">&#8250;</button>' : '') +
            '<button type="button" class="ln-ctrl" data-ln-close aria-label="' + (zh ? '收起公告' : 'Dismiss notice') + '">×</button>' +
          '</div>' +
        '</div>'

      const pBtn = host.querySelector('[data-ln-prev]')
      const nBtn = host.querySelector('[data-ln-next]')
      const cBtn = host.querySelector('[data-ln-close]')
      if (pBtn) pBtn.addEventListener('click', () => step(-1))
      if (nBtn) nBtn.addEventListener('click', () => step(1))
      if (cBtn) cBtn.addEventListener('click', () => {
        stop()
        host.hidden = true
        try { sessionStorage.setItem('mapleos:notice:closed', '1') } catch (_) {}
      })
      host.querySelectorAll('[data-ln-dot]').forEach((dot) => {
        dot.addEventListener('click', () => {
          const next = Number(dot.getAttribute('data-ln-dot'))
          if (Number.isFinite(next)) { idx = next; paint(); start() }
        })
      })
    }

    const start = () => {
      stop()
      if (items.length > 1 && !host.hidden && !document.hidden) {
        timer = window.setInterval(() => { idx = (idx + 1) % items.length; paint() }, NOTICE_INTERVAL_MS)
      }
    }
    const step = (d) => {
      if (items.length < 2) return
      idx = (idx + d + items.length) % items.length
      paint()
      start()
    }
    const render = () => {
      stop()
      items = buildItems()
      idx = 0
      paint()
      start()
    }

    host.addEventListener('pointerenter', stop)
    host.addEventListener('pointerleave', start)
    host.addEventListener('focusin', stop)
    host.addEventListener('focusout', start)
    host.addEventListener('keydown', (e) => {
      if (e.key === 'ArrowLeft') { e.preventDefault(); step(-1) }
      else if (e.key === 'ArrowRight') { e.preventDefault(); step(1) }
    })
    let touchX = null
    host.addEventListener('touchstart', (e) => { touchX = e.touches && e.touches[0] ? e.touches[0].clientX : null }, { passive: true })
    host.addEventListener('touchend', (e) => {
      if (touchX == null) return
      const dx = (e.changedTouches && e.changedTouches[0] ? e.changedTouches[0].clientX : touchX) - touchX
      touchX = null
      if (Math.abs(dx) >= 36) step(dx < 0 ? 1 : -1)
    }, { passive: true })
    document.addEventListener('visibilitychange', () => (document.hidden ? stop() : start()))

    render()
    return { rerender: render }
  }

  function renderSponsorsSection(mdc, payload) {
    const host = document.getElementById('sponsors')
    if (!host || !payload) return
    const list = mdc.getCommercialSponsors(payload)
    if (!list.length) { host.hidden = true; return }
    host.hidden = false
    const zh = isZh()
    host.innerHTML =
      '<div class="wrap">' +
        '<div class="section-head mos-fed-head">' +
          '<div>' +
            '<h2 id="mapleOsSponsorsTitle">' + (zh ? '赞助商与生态伙伴' : 'Sponsors & Ecosystem Partners') + '</h2>' +
            '<p>' + (zh ? '赞助商清单实时同步自主站 SCALE OS · 全部商业/联盟链接均透明披露，绝不影响真值门禁与架构中立性。' : 'Synced live from SCALE OS master SSOT. Every sponsored/affiliate link is explicitly disclosed and never affects honesty gates.') + '</p>' +
          '</div>' +
          '<a class="btn btn-ghost" href="' + MASTER_ORIGIN + '/sponsors" target="_blank" rel="noopener noreferrer">' + (zh ? '成为赞助商 ↗' : 'Become a Sponsor ↗') + '</a>' +
        '</div>' +
        '<div class="grid mos-fed-grid">' +
          list.map((s) =>
            '<article class="card mos-fed-card">' +
              '<div class="mos-fed-top">' +
                '<span class="mos-fed-badge is-accent">' + esc(zh ? (s.badge || '赞助商') : (s.badgeEn || 'SPONSOR')) + '</span>' +
                '<span class="mos-fed-host">' + esc(s.displayUrl || '') + '</span>' +
              '</div>' +
              '<h3>' + esc(zh ? s.name : (s.nameEn || s.name)) + '</h3>' +
              '<p>' + esc(zh ? (s.tagline || s.bannerText || '') : (s.taglineEn || s.bannerTextEn || s.tagline || '')) + '</p>' +
              '<div class="mos-fed-foot">' +
                '<a class="btn btn-primary" href="' + esc(s.url) + '" target="_blank" rel="sponsored noopener noreferrer">' + esc(zh ? (s.ctaLabel || '立即体验') : (s.ctaLabelEn || 'Try Now')) + ' ↗</a>' +
              '</div>' +
            '</article>'
          ).join('') +
        '</div>' +
        '<p class="note">' + (zh ? '披露说明：带 rel="sponsored" 的链接为推广/联盟链接，你的价格不变，本站可能获得少量返佣支持开发。' : 'Disclosure: links marked rel="sponsored" are affiliate/sponsored placements — your price never changes.') + '</p>' +
      '</div>'
  }

  function renderCommunityQr(mdc, payload) {
    const qr = mdc.resolveCommunityQrUrls(payload, {
      localWechatQr: './assets/wechat-group-qr.webp',
      localZsxqQr: './assets/knowledge-planet-poster.webp',
      localWechatPublicQr: './assets/wechat-public-qr.jpg',
    })
    document.querySelectorAll('img[data-mpk-qr="zsxq"]').forEach((img) => {
      mdc.bindResilientImg(img, qr.zsxq)
      img.addEventListener('load', () => {
        if (img.currentSrc || img.src) img.setAttribute('data-zoom-src', img.currentSrc || img.src)
      })
    })
    document.querySelectorAll('img[src*="wechat-public.jpg"]').forEach((img) => {
      mdc.bindResilientImg(img, qr.wechatPublic.concat(['./assets/wechat-public.jpg']))
      img.addEventListener('load', () => {
        if (img.currentSrc || img.src) img.setAttribute('data-zoom-src', img.currentSrc || img.src)
      })
    })

    const host = document.getElementById('mapleOsCommunityQr')
    if (!host) return
    const zh = isZh()
    host.innerHTML =
      '<div class="mos-qr-grid">' +
        '<div class="mos-qr-card">' +
          '<span class="mos-qr-frame"><img id="mapleOsFedWxQr" alt="' + (zh ? '微信技术交流群二维码' : 'WeChat Tech Group QR') + '" decoding="async" /></span>' +
          '<div><strong>' + (zh ? '微信技术交流群' : 'WeChat Tech Group') + '</strong><small>' + (zh ? '二维码优先与主站实时同步，断网自动回退本地备份' : 'Synced live with master · offline local fallback') + '</small></div>' +
        '</div>' +
        '<div class="mos-qr-card">' +
          '<span class="mos-qr-frame"><img id="mapleOsFedZsxqQr" alt="' + (zh ? '知识星球二维码' : 'Knowledge Planet QR') + '" decoding="async" /></span>' +
          '<div><strong>' + (zh ? '知识星球 · 枫琳 Agent 社群' : 'Knowledge Planet · Fenglin') + '</strong><small>' + (zh ? '夏韵鸿峰 · Rust 微内核、MCP 与多端桌宠实战交流' : 'Rust microkernel, native MCP & multi-pet engineering') + '</small></div>' +
        '</div>' +
        '<div class="mos-qr-card">' +
          '<span class="mos-qr-frame"><img id="mapleOsFedPubQr" alt="' + (zh ? '微信公众号二维码' : 'WeChat Official Account QR') + '" decoding="async" /></span>' +
          '<div><strong>' + (zh ? '微信公众号 · 鸿枫技术栈' : 'WeChat Official · Hongfeng') + '</strong><small>' + (zh ? '主站统一同步 · Rust 工程架构与版本发布' : 'Synced live with master · Rust architecture & releases') + '</small></div>' +
        '</div>' +
      '</div>'
    mdc.bindResilientImg(document.getElementById('mapleOsFedWxQr'), qr.wechat)
    mdc.bindResilientImg(document.getElementById('mapleOsFedZsxqQr'), qr.zsxq)
    mdc.bindResilientImg(document.getElementById('mapleOsFedPubQr'), qr.wechatPublic)
  }

  function createWorksRenderer(mdc) {
    const host = document.getElementById('worksMatrix')
    let group = 'all'
    let items = []
    const paint = () => {
      if (!host || !items.length) return
      const zh = isZh()
      const groups = [
        { id: 'all', label: zh ? '全部作品' : 'All' },
        { id: 'flagship', label: zh ? '旗舰作品' : 'Flagship' },
        { id: 'opensource', label: zh ? '开源生态' : 'Open Source' },
        { id: 'online', label: zh ? '在线应用' : 'Online Apps' },
      ]
      const filtered = group === 'all' ? items : items.filter((w) => w.group === group)
      host.innerHTML =
        '<div class="wrap">' +
          '<div class="section-head mos-fed-head">' +
            '<div>' +
              '<h2 id="mapleOsWorksTitle">' + (zh ? '鸿枫作品矩阵' : 'Hongmaple Works Matrix') + '</h2>' +
              '<p>' + (zh ? '数据源实时同步自主站 SCALE OS · 涵盖工作流、记忆 OS、插件套装与在线 AI 应用。' : 'Synced live from SCALE OS master SSOT — workflows, memory OS, plugin packs & AI apps.') + '</p>' +
            '</div>' +
            '<a class="btn btn-ghost" href="' + MASTER_ORIGIN + '/works" target="_blank" rel="noopener noreferrer">' + (zh ? '主站完整矩阵 ↗' : 'Master Works ↗') + '</a>' +
          '</div>' +
          '<div class="mos-fed-tabs">' +
            groups.map((g) => {
              const c = g.id === 'all' ? items.length : items.filter((w) => w.group === g.id).length
              return '<button type="button" class="chip' + (g.id === group ? ' active' : '') + '" data-mos-group="' + g.id + '">' + esc(g.label) + ' (' + c + ')</button>'
            }).join('') +
          '</div>' +
          '<div class="grid mos-fed-grid">' +
            filtered.map((w) => {
              const isSelf = mdc.isCurrentWork(w, 'maple-os')
              const shot = w.screenshotUrl || (w.screenshot && w.screenshot.charAt(0) === '/' ? MASTER_ORIGIN + w.screenshot : '')
              return '<article class="card mos-fed-card' + (isSelf ? ' is-current' : '') + '">' +
                (shot ? '<div class="mos-fed-shot"><img src="' + esc(shot) + '" alt="' + esc(w.screenshotAlt || w.name) + '" loading="lazy" decoding="async" onerror="this.parentElement.style.display=\'none\'"></div>' : '') +
                '<div class="mos-fed-top">' +
                  '<span class="mos-fed-badge' + (isSelf ? ' is-accent' : '') + '">' + esc(isSelf ? (zh ? '当前站点' : 'CURRENT SITE') : (w.badge || w.group || '')) + '</span>' +
                  (w.githubUrl ? '<a class="mos-fed-host" href="' + esc(w.githubUrl) + '" target="_blank" rel="noopener noreferrer">GitHub ↗</a>' : '') +
                '</div>' +
                '<h3>' + esc(w.name) + '</h3>' +
                '<p>' + esc(w.tagline || w.category || '') + '</p>' +
                '<div class="mos-fed-foot">' +
                  (isSelf
                    ? '<span class="btn btn-ghost">' + (zh ? '当前所在站点' : 'Current Site') + '</span>'
                    : '<a class="btn btn-primary" href="' + esc(w.siteUrl) + '" target="_blank" rel="noopener noreferrer">' + (zh ? '访问官网 ↗' : 'Visit Site ↗') + '</a>') +
                  (w.githubUrl ? '<a class="btn btn-ghost" href="' + esc(w.githubUrl) + '" target="_blank" rel="noopener noreferrer">' + (zh ? '源码' : 'Source') + '</a>' : '') +
                '</div>' +
              '</article>'
            }).join('') +
          '</div>' +
        '</div>'
      host.querySelectorAll('[data-mos-group]').forEach((btn) => {
        btn.addEventListener('click', () => { group = btn.getAttribute('data-mos-group') || 'all'; paint() })
      })
    }
    return {
      update: (payload) => {
        if (payload && Array.isArray(payload.works) && payload.works.length) { items = payload.works; paint() }
      },
      rerender: paint,
    }
  }

  function createFriendsRenderer(mdc) {
    const host = document.getElementById('friends')
    let list = []
    const paint = () => {
      if (!host || !list.length) return
      const zh = isZh()
      host.innerHTML =
        '<div class="wrap">' +
          '<div class="section-head mos-fed-head">' +
            '<div>' +
              '<h2 id="mapleOsFriendsTitle">' + (zh ? '友情链接' : 'Friend Links') + '</h2>' +
              '<p>' + (zh ? '数据源实时同步自主站 SCALE OS · 同系作品与开源生态伙伴。' : 'Synced live from SCALE OS — sister projects & open-source ecosystem partners.') + '</p>' +
            '</div>' +
            '<a class="btn btn-ghost" href="' + MASTER_ORIGIN + '/friends" target="_blank" rel="noopener noreferrer">' + (zh ? '申请友链 / 主站 ↗' : 'Master Friends ↗') + '</a>' +
          '</div>' +
          '<div class="grid mos-fed-grid">' +
            list.map((f) =>
              '<article class="card mos-fed-card">' +
                '<div class="mos-fed-top">' +
                  '<span class="mos-fed-badge">' + esc(zh ? (f.badge || '友情链接') : (f.badgeEn || f.badge || 'Friend')) + '</span>' +
                  '<span class="mos-fed-host">' + esc(f.displayUrl || '') + '</span>' +
                '</div>' +
                '<h3><a href="' + esc(f.url) + '" target="_blank" rel="noopener noreferrer">' + esc(f.name) + ' ↗</a></h3>' +
                '<p>' + esc(zh ? (f.tagline || '') : (f.taglineEn || f.tagline || '')) + '</p>' +
                '<div class="mos-fed-foot">' +
                  '<a class="btn btn-ghost" href="' + esc(f.url) + '" target="_blank" rel="noopener noreferrer">' + (zh ? '直达站点 ↗' : 'Visit ↗') + '</a>' +
                  (f.pluginUrl ? '<a class="btn btn-ghost" href="' + esc(f.pluginUrl) + '" target="_blank" rel="noopener noreferrer">' + esc(f.pluginLabel || (zh ? '配套插件' : 'Plugin')) + ' ↗</a>' : '') +
                '</div>' +
              '</article>'
            ).join('') +
          '</div>' +
        '</div>'
    }
    return {
      update: (payload) => {
        if (!payload) return
        list = mdc.filterFriendsForSubsite(payload, 'maple-os')
        paint()
      },
      rerender: paint,
    }
  }

  function boot() {
    initMasterNavDropdown()
    const mdc = window.MapleDataClient
    const noticeApi = mountLocalNotice(mdc)
    if (!mdc) return

    const railApi = mountPartnerRail(mdc)
    const worksApi = createWorksRenderer(mdc)
    const friendsApi = createFriendsRenderer(mdc)
    let latestSponsors = null

    const applySponsors = (res) => {
      if (!res || !res.data) return
      latestSponsors = res.data
      if (railApi) railApi.render(res.data)
      renderSponsorsSection(mdc, res.data)
      renderCommunityQr(mdc, res.data)
    }
    const fbS = mdc.getFallback('sponsors')
    if (fbS) applySponsors({ data: fbS })
    mdc.loadSponsors(applySponsors).then((r) => { if (r && r.source !== 'fallback') applySponsors(r) })

    const fbW = mdc.getFallback('works')
    if (fbW) worksApi.update(fbW)
    mdc.loadWorks((r) => { if (r && r.data) worksApi.update(r.data) })
      .then((r) => { if (r && r.source !== 'fallback' && r.data) worksApi.update(r.data) })

    const fbF = mdc.getFallback('friends')
    if (fbF) friendsApi.update(fbF)
    mdc.loadFriends((r) => { if (r && r.data) friendsApi.update(r.data) })
      .then((r) => { if (r && r.source !== 'fallback' && r.data) friendsApi.update(r.data) })

    const langBtn = document.getElementById('langToggle')
    if (langBtn) {
      langBtn.addEventListener('click', () => {
        setTimeout(() => {
          if (noticeApi) noticeApi.rerender()
          if (railApi) railApi.rerender()
          if (latestSponsors) {
            renderSponsorsSection(mdc, latestSponsors)
            renderCommunityQr(mdc, latestSponsors)
          }
          worksApi.rerender()
          friendsApi.rerender()
        }, 0)
      })
    }
  }

  if (document.readyState === 'loading') document.addEventListener('DOMContentLoaded', boot)
  else boot()
})()
