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
    if (!rail || !mdc || typeof mdc.mountUnifiedCarousel !== 'function') return null

    let ctrl = null
    let lastData = null

    const render = (payload) => {
      if (!payload) return
      lastData = payload
      const lang = isZh() ? 'zh' : 'en'
      const builtSlides = mdc.buildSubsiteRailSlides(payload, {
        siteId: 'maple-os',
        siteName: 'MapleOS',
        lang,
      }) || []
      if (!builtSlides.length) return
      if (!ctrl) {
        ctrl = mdc.mountUnifiedCarousel(rail, {
          palette: 'maple-os',
          role: 'sponsor',
          sticky: 'sticky',
          headerSelector: '.site-header',
          theme: 'auto',
          dismissible: false,
          lang,
          ariaLabel: lang === 'en' ? 'Official site and sponsor partners' : '主站与赞助伙伴轮播',
          slides: builtSlides,
        })
      } else {
        ctrl.update(builtSlides, { lang })
      }
    }

    return { render, rerender: () => { if (lastData) render(lastData) } }
  }

  function mountLocalNotice(mdc) {
    const host = document.getElementById('mapleOsNoticeBar')
    if (!host || !mdc || typeof mdc.mountUnifiedCarousel !== 'function') return null

    let ctrl = null

    const buildItems = () => {
      const zh = isZh()
      const list = [
        {
          tag: 'v3.0.0',
          name: zh ? 'MapleOS v3.0.0 主线已落地' : 'MapleOS v3.0.0 mainline',
          copy: zh
            ? '15 个纯 Rust Crate 微内核、Tauri 2 桌面端、原生 MCP 网关与多桌宠离线语音。'
            : '15 pure-Rust crates, Tauri 2 desktop, native MCP gateway & offline multi-pet voice.',
          href: '#features',
          cta: zh ? '核心特性' : 'Features',
        },
        {
          tag: zh ? '多端联动' : 'MESH',
          name: zh ? 'Pinned-TLS 多机互联与移动端伴侣' : 'Pinned-TLS Multi-PC Mesh & Mobile Companion',
          copy: zh
            ? '支持 Tailscale / 局域网 Ed25519 多机互联、Android 悬浮桌宠与企微/飞书/钉钉/QQ 审批。'
            : 'Ed25519 mesh, Android floating pet & WeCom/Feishu/DingTalk/QQ approvals.',
          href: '#workspace',
          cta: zh ? '工作台' : 'Workspace',
        },
        {
          tag: zh ? '真值门禁' : 'HONESTY',
          name: zh ? '严格真值诚实性与零密钥干涉' : 'Strict truth honesty & zero key interference',
          copy: zh
            ? '绝不触碰用户模型 API Key 与供应商配置，支持 AGPL 洁净室隔离。'
            : 'Never touches your API keys or vendor configs; clean-room AGPL isolation.',
          href: '#install',
          cta: zh ? '安装指南' : 'Install',
        },
        {
          tag: zh ? '工作台' : 'T3 LAB',
          name: zh ? '惰性 T3 工作台空闲零内存' : 'Lazy T3 Workbench (0.0 MB idle)',
          copy: zh
            ? '按需拉起 Git Worktree、回合快照、行级 Diff 与原生 PTY 终端。'
            : 'On-demand Git Worktrees, turn checkpoints, diffs & native PTY streaming.',
          href: '#workspace',
          cta: zh ? '查看' : 'Explore',
        },
        {
          tag: 'SDK v2',
          name: '@magpie-deck/plugin-sdk & PetPack v1',
          copy: zh ? '声明式桌宠规范，支持最小权限沙箱扩展。' : 'Declarative pet format with sandboxed plugin host.',
          href: './PLUGIN-SDK.md',
          cta: zh ? '查看文档' : 'Docs',
        },
      ]
      return mdc.buildSubsiteNoticeSlides(list, {
        lang: zh ? 'zh' : 'en',
        includeMasterAnnouncements: true,
        maxMasterNotices: 2,
        sponsorGuide: {
          href: '#sponsors',
          name: '赞助商与伙伴席位',
          nameEn: 'Sponsor & Partner Slot',
          copy: '面向优质 AI 与开发者产品开放品牌合作席位，查看合作区',
          copyEn: 'Brand & partner placements open for AI & developer products',
          cta: '前往赞助区',
          ctaEn: 'Sponsors',
        },
        aboutGuide: {
          href: '#community',
          name: 'MapleOS · 社区与关于',
          nameEn: 'MapleOS · About & Community',
          copy: '加入微信技术交流群与知识星球，交流多 Agent 指挥工作站与路线图',
          copyEn: 'Join WeChat group, Knowledge Planet & explore MapleOS roadmap',
          cta: '加入社区',
          ctaEn: 'Community',
        },
      })
    }

    const render = () => {
      const lang = isZh() ? 'zh' : 'en'
      const slides = buildItems()
      if (!ctrl) {
        ctrl = mdc.mountUnifiedCarousel(host, {
          palette: 'maple-os',
          role: 'notice',
          sticky: false,
          theme: 'auto',
          dismissible: false,
          lang,
          ariaLabel: lang === 'en' ? 'Sponsors, community & MapleOS notices' : '赞助入口、社区与站内公告轮播',
          slides,
        })
      } else {
        ctrl.update(slides, { lang })
      }
    }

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
            '<p>' + (zh ? '精选优质 AI 与开发者生态合作伙伴，不影响架构中立性与开源体验。' : 'Selected AI and developer ecosystem partners. Independent from architecture and technical reviews.') + '</p>' +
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
        '<p class="note">' + (zh ? '生态合作外链均已清晰区分，外部服务由对应平台提供。' : 'Partner links are clearly distinguished. External services are provided by their respective platforms.') + '</p>' +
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
          '<div><strong>' + (zh ? '微信技术交流群' : 'WeChat Tech Group') + '</strong><small>' + (zh ? '扫码加入交流多端工程与 Agent 实践' : 'Scan to join for engineering & agent discussions') + '</small></div>' +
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
              '<p>' + (zh ? '涵盖工作流、记忆系统、插件套装与在线 AI 应用的产品矩阵。' : 'Works across workflows, memory systems, plugin packs & AI apps.') + '</p>' +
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
              '<p>' + (zh ? '精选同系作品与开源生态伙伴站点。' : 'Sister projects & open-source ecosystem partners.') + '</p>' +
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
    const pulseHost = document.getElementById('mapleOsSitePulse')
    const hudCtrl = pulseHost && typeof mdc.mountSiteTelemetryHud === 'function'
      ? mdc.mountSiteTelemetryHud(pulseHost, { site: 'maple-os', palette: 'maple-os', theme: 'auto', variant: 'compact', lang: isZh() ? 'zh' : 'en' })
      : null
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
          if (hudCtrl) hudCtrl.update({ lang: isZh() ? 'zh' : 'en' })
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
