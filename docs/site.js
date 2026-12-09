(function () {
  var REPO = "https://github.com/hongmaple0820/magpie-deck";

  var I18N = {
    en: {
      brandSub: "鹊枢 · Rust + Tauri 2 Control Plane",
      navFeatures: "Architecture",
      navPackages: "Workspace",
      navInstall: "Build & Install",
      navCommunity: "Community",
      heroEyebrow: "v2.0.0-rc.0 · Rust + Tauri 2 · React 18 · Flutter & Wearables",
      heroTitle: "One Native Control Plane for Multi-Agent Monitoring, Approvals, IM Bots & Desktop Pets",
      heroLead: "Observe real agent sessions with a 7-state Truth Model, enforce RiskGuard approvals from Desktop, Mobile/Tailscale, Watch, or WeCom/QQ IM bots, and host sandboxed plugins + multi-pet companions—without ever touching your model keys or agent configs.",
      heroCta: "Build & Run v2.0",
      heroSdk: "Plugin & PetPack SDK",
      heroRepo: "View on GitHub",
      stat1: "Native Shell + Axum Daemon",
      stat2: "Modular Cargo Workspace",
      stat3: "Builtin / External RPC / PetPack",
      stat4: "Bearer-Auth + HUD Proxy Ready",
      featTitle: "Core Subsystems in v2.0.0-rc.0",
      featSub: "Strict privilege isolation, Obsidian/Ceramic ergonomics, and zero config mutation on your underlying coding agents.",
      f1Title: "7-State Truth & RiskGuard",
      f1Body: "Reconciles Claude, Codex, Antigravity, OpenCode, and DSH signals into real execution states with 15-minute high-risk confirmation breakers.",
      f2Title: "Tauri 2 + Obsidian/Ceramic UI",
      f2Body: "Compact React 18 / TypeScript cockpit bundling directly into magpie-deck.exe with live SSE feeds, PTY workbench, and Git diff preview.",
      f3Title: "IM Bot Bus (WeCom · QQ · Bilibili)",
      f3Body: "Signed /webhook/wecom AES callbacks, QQ OneBot v11 WebSocket worker, /bind chat allowlists, and pet-only Bilibili Live Danmaku theater.",
      f4Title: "Multi-Pet Stage & PetPack v1",
      f4Body: "Up to 6 concurrent companions with 1D repulsion physics, paper-plane handoffs, Focus Shield, and VP9/HEVC transparent video rigs.",
      f5Title: "Sandboxed External Plugins",
      f5Body: "Out-of-process stdio-jsonrpc workers (stripped daemon tokens, 3s RPC timeout) paired with connect-src 'none' iframe panels.",
      f6Title: "Mesh, Mobile & Wearables",
      f6Body: "Tailscale, ZeroTier, WireGuard, and LAN pairing bridging Flutter mobile plus Xiaomi Vela, HarmonyOS, and watchOS quick approvals.",
      pkgTitle: "Cargo Workspace & Multi-Platform Apps",
      pkgSub: "13 Rust crates plus desktop, mobile, wearable, and SDK reference modules.",
      colLayer: "Module / Path",
      colKind: "Kind",
      colRole: "Responsibility",
      pContracts: "TruthState, ApprovalAsk, PluginManifest v2, PetPack v1 & IM schemas",
      pCore: "magpie-deckd Axum HTTP/SSE server, SQLite storage & route bus (:3477)",
      pTruth: "Session scanners, 7-state honesty arbiter & quota telemetry",
      pBench: "RiskGuard assessment, diff inspection & PTY workbench",
      pPets: "Multi-pet physics, PetPack v1 loader & stdio-jsonrpc plugin isolation",
      pMesh: "WeCom/OneBot/Bilibili IM bus, Tailscale mesh, wearables & bundles",
      pDesktop: "Native Windows/macOS/Linux shell + Vite/React 18 Obsidian/Ceramic UI",
      pMobile: "Flutter app, wear-vela/harmony/watchos & sample external JSON-RPC plugin",
      instTitle: "Interactive Build & Verification",
      instSub: "Choose Desktop Tauri, Daemon CLI, Release/Wearables, or Full Compliance Gates.",
      tabDesktop: "Desktop (Tauri 2)",
      tabDaemon: "Daemon CLI",
      tabRelease: "Releases & Wear",
      tabSource: "Full Gates",
      optUiBuild: "Build cockpit-ui bundle first (npm run build)",
      optReleaseBin: "Compile optimized --release binary",
      optStartPort: "Print --help / verify port 3477 CLI",
      delRelease: "GitHub Release",
      delWear: "Wear Vela Tests",
      cmdLabel: "Command Snippet",
      copyBtn: "Copy",
      extraNpx: "Bundles apps/cockpit-ui/dist cleanly into the native Tauri 2 desktop binary.",
      extraNpm: "Runs the standalone Rust Axum daemon (magpie-deckd) on localhost:3477 with Bearer auth.",
      extraGhOnline: "Prebuilt .msi / NSIS (.exe), .dmg, .AppImage, and Flutter/Wear CI artifacts on GitHub Releases.",
      extraGhOffline: "Runs the zero-dependency Wear Vela action template unit test suite locally.",
      extraSource: "Validates all Rust crates, desktop checks, 7-state honesty, and compliance invariants.",
      comTitle: "Author, Community & Sponsorship",
      comSub: "Built by 鸿枫 (hongmaple). Open source core under dual-license terms; commercial licensing & ecosystem channels below.",
      contactCardTitle: "Author & Social Channels",
      lblAuthor: "Author",
      lblSite: "Website",
      lblEmail: "Commercial Email",
      lblWx: "WeChat",
      lblQq: "QQ",
      lblQqGroup: "Tech QQ Group (Tech Discussion Only)",
      lblZsxq: "Knowledge Planet · 枫琳agent社群",
      commNote: "QQ group 628043364 is strictly for technical discussion; please reach out via Email, Website, WeChat, or QQ for commercial licensing.",
      capWxPay: "WeChat Sponsor · 微信赞赏",
      capZfb: "Alipay Sponsor · 支付宝赞赏"
    },
    zh: {
      brandSub: "鹊枢 · 纯 Rust + Tauri 2 控制平面",
      navFeatures: "核心架构",
      navPackages: "工作区模块",
      navInstall: "构建与安装",
      navCommunity: "作者与社群",
      heroEyebrow: "v2.0.0-rc.0 · 纯 Rust + Tauri 2 · React 18 · 手机与穿戴",
      heroTitle: "跨设备 AI Agent 实时监控、高危审批、IM 机器人与多桌宠原生控制台",
      heroLead: "以 7 态诚实真相模型汇聚多 Agent 会话状态，支持桌面端、Tailscale 手机端、智能手表及企微/QQ 机器人安全审批，内置沙箱插件与多桌宠同台协同——绝不改动底层 Agent 的模型配置与密钥。",
      heroCta: "快速构建 v2.0",
      heroSdk: "插件与桌宠 SDK",
      heroRepo: "访问 GitHub 仓库",
      stat1: "原生桌面壳 + Axum 守护进程",
      stat2: "模块化 Rust 工作区",
      stat3: "内置 / 外部 RPC / PetPack",
      stat4: "3477 鉴权 + HUD 反向代理",
      featTitle: "v2.0.0-rc.0 核心子系统",
      featSub: "最小权限沙箱隔离、Obsidian/Ceramic 双态质感，以及对底层 Agent 零侵入的架构承诺。",
      f1Title: "7 态真相模型与 RiskGuard",
      f1Body: "统一汇聚 Claude、Codex、Antigravity、OpenCode 与 DSH 会话，配合 15 分钟高危操作二次确认熔断。",
      f2Title: "Tauri 2 原生壳 + React 驾驶舱",
      f2Body: "React 18 / TypeScript 前端直接打包内嵌至 magpie-deck.exe，提供 SSE 实时流、PTY 终端工作台与 Git Diff。",
      f3Title: "IM 机器人总线（企微 · QQ · B 站）",
      f3Body: "支持 /webhook/wecom AES 回调、QQ OneBot v11 WebSocket、/bind 聊天白名单，以及严格隔离的 B 站直播桌宠弹幕剧场。",
      f4Title: "多桌宠舞台与 PetPack v1",
      f4Body: "支持最多 6 只桌宠防重叠斥力游走、纸飞机跨宠交接、Focus Shield 专注护盾与 VP9/HEVC 透明视频皮肤包。",
      f5Title: "外部沙箱插件宿主",
      f5Body: "子进程 stdio-jsonrpc 自动剥离守护进程敏感令牌（3 秒超时），前端面板强制运行于 connect-src 'none' iframe 沙箱。",
      f6Title: "跨设备 Mesh 与穿戴端",
      f6Body: "结合 Tailscale / ZeroTier / WireGuard / 局域网直连，打通 Flutter 手机端与小米 Vela、鸿蒙、watchOS 腕上快捷审批。",
      pkgTitle: "Cargo 工作区与多端应用矩阵",
      pkgSub: "13 个核心 Rust Crate，以及桌面、移动端、穿戴端和外部插件示例工程。",
      colLayer: "模块 / 路径",
      colKind: "类型",
      colRole: "职责说明",
      pContracts: "TruthState、ApprovalAsk、PluginManifest v2、PetPack v1 与 IM 协议契约",
      pCore: "magpie-deckd Axum HTTP/SSE 服务端、SQLite 持久化与 :3477 路由总线",
      pTruth: "多源会话扫描器、7 态诚实性仲裁与配额遥测统计",
      pBench: "RiskGuard 风险评估、工作区 Git Diff 检视与 PTY 终端",
      pPets: "多桌宠物理防碰撞、PetPack v1 资产加载与 stdio-jsonrpc 插件隔离宿主",
      pMesh: "企微/OneBot/B 站 IM 总线、Tailscale Mesh 配对、穿戴协议与交付打包",
      pDesktop: "Windows / macOS / Linux 原生 Tauri 2 壳与 Vite/React 18 驾驶舱界面",
      pMobile: "Flutter 手机客户端、wear-vela/harmony/watchos 穿戴端与外部插件示例",
      instTitle: "交互式构建与验收命令",
      instSub: "按场景切换 Tauri 桌面构建、Daemon CLI、发行包/穿戴测试或全量门禁校验。",
      tabDesktop: "Tauri 2 桌面端",
      tabDaemon: "Daemon 守护进程",
      tabRelease: "发行包与穿戴",
      tabSource: "全量测试与门禁",
      optUiBuild: "先构建 cockpit-ui 前端资源（npm run build）",
      optReleaseBin: "编译 --release 优化版本二进制",
      optStartPort: "查看 --help 参数与 3477 端口选项",
      delRelease: "GitHub 发行包",
      delWear: "Wear Vela 单测",
      cmdLabel: "命令行代码",
      copyBtn: "复制",
      extraNpx: "自动将 apps/cockpit-ui/dist 打包内嵌进原生 Tauri 2 桌面可执行文件。",
      extraNpm: "在本地 3477 端口启动纯 Rust Axum 守护进程（magpie-deckd），默认开启 Bearer 鉴权。",
      extraGhOnline: "可在 GitHub Releases 获取 .msi / NSIS (.exe)、.dmg、.AppImage 以及 Flutter/Wear CI 构建产物。",
      extraGhOffline: "在本地运行零依赖的小米 Vela 穿戴端动作模板单元测试。",
      extraSource: "覆盖全工作区 Rust 单测、诚实性门禁与作者/协议合规校验。",
      comTitle: "作者、社群、自媒体与赞赏支持",
      comSub: "由 鸿枫 (hongmaple) 开发维护。核心采用双轨开源/商业授权协议，欢迎技术交流或联系商业授权。",
      contactCardTitle: "作者与官方渠道",
      lblAuthor: "作者",
      lblSite: "个人官网",
      lblEmail: "商业授权邮箱",
      lblWx: "微信号",
      lblQq: "QQ 号",
      lblQqGroup: "技术交流 QQ 群（仅限技术交流）",
      lblZsxq: "知识星球 · 枫琳agent社群",
      commNote: "QQ 群 628043364 仅限技术交流；商业授权与定制合作请走邮箱、官网或联系作者微信/QQ。",
      capWxPay: "微信赞赏",
      capZfb: "支付宝赞赏"
    }
  };

  var state = {
    lang: "en",
    method: "npx",
    os: "win",
    delivery: "online",
    opts: {
      npxGithub: true,
      npmGithub: false,
      npmStart: true,
      test: true,
      gates: true,
      soak: false
    }
  };

  function load(k) {
    try { return localStorage.getItem(k); } catch (e) { return null; }
  }

  function store(k, v) {
    try { localStorage.setItem(k, v); } catch (e) { /* ignore */ }
  }

  function applyLang(lang) {
    state.lang = lang === "zh" ? "zh" : "en";
    store("magpie_deck.lang", state.lang);
    document.documentElement.lang = state.lang === "zh" ? "zh-CN" : "en";
    var dict = I18N[state.lang];
    var nodes = document.querySelectorAll("[data-i18n]");
    for (var i = 0; i < nodes.length; i++) {
      var key = nodes[i].getAttribute("data-i18n");
      if (key && dict[key]) nodes[i].textContent = dict[key];
    }

    var langBtn = document.getElementById("langToggle");
    if (langBtn) {
      langBtn.textContent = state.lang === "zh" ? "EN" : "中文";
    }
    renderInstall();
  }

  function buildCommand() {
    var lines = [];
    if (state.method === "npx") {
      if (state.opts.npxGithub) {
        lines.push("cd apps/cockpit-ui && npm install && npm run build && cd ../..");
      }
      lines.push("cargo build --release -p magpie-deck");
      return lines.join("\n");
    }

    if (state.method === "npm") {
      if (state.opts.npmGithub) {
        lines.push("cargo build --release -p magpie-core --bin magpie-deckd");
      } else {
        lines.push("cargo run -p magpie-core --bin magpie-deckd");
      }
      if (state.opts.npmStart) {
        lines.push("cargo run -p magpie-core --bin magpie-deckd -- --help");
      }
      return lines.join("\n");
    }

    if (state.method === "github-offline") {
      if (state.delivery === "offline") {
        lines.push("cd apps/wear-vela");
        lines.push("node --test test/*.test.mjs");
      } else {
        lines.push("# Download prebuilt Tauri 2 installers from " + REPO + "/releases");
        if (state.os === "win") {
          lines.push("# Windows: magpie-deck_*_x64-setup.exe or .msi (requires WebView2)");
        } else {
          lines.push("# macOS: .dmg · Linux: .AppImage / .deb");
        }
      }
      return lines.join("\n");
    }

    lines.push("git clone " + REPO + ".git");
    lines.push("cd magpie-deck");
    if (state.opts.test) lines.push("cargo test --workspace");
    if (state.opts.gates) {
      lines.push("npm run check:honesty");
      lines.push("npm run check:compliance");
    }
    if (state.opts.soak) {
      lines.push("cd apps/cockpit-ui && npm run typecheck");
    }
    return lines.join("\n");
  }

  function updateMethodPanels() {
    var map = {
      npx: "panelNpx",
      npm: "panelNpm",
      "github-offline": "panelGithubOffline",
      source: "panelSource"
    };
    for (var k in map) {
      if (!Object.prototype.hasOwnProperty.call(map, k)) continue;
      var el = document.getElementById(map[k]);
      if (!el) continue;
      if (k === state.method) el.classList.remove("hidden");
      else el.classList.add("hidden");
    }
  }

  function renderInstall() {
    updateMethodPanels();
    var codeEl = document.getElementById("installCode");
    if (codeEl) codeEl.textContent = buildCommand();

    var dict = I18N[state.lang];
    var extra = document.getElementById("installExtra");
    if (extra) {
      if (state.method === "npx") extra.textContent = dict.extraNpx;
      else if (state.method === "npm") extra.textContent = dict.extraNpm;
      else if (state.method === "github-offline") {
        extra.textContent = state.delivery === "offline" ? dict.extraGhOffline : dict.extraGhOnline;
      } else {
        extra.textContent = dict.extraSource;
      }
    }
  }

  function bindGroup(selector, attr, onChange) {
    var els = document.querySelectorAll(selector);
    for (var i = 0; i < els.length; i++) {
      els[i].addEventListener("click", function () {
        for (var j = 0; j < els.length; j++) els[j].classList.remove("active");
        this.classList.add("active");
        onChange(this.getAttribute(attr));
        renderInstall();
      });
    }
  }

  function bindOpt(id, key) {
    var el = document.getElementById(id);
    if (!el) return;
    state.opts[key] = el.checked;
    el.addEventListener("change", function () {
      state.opts[key] = el.checked;
      renderInstall();
    });
  }

  function bindInstaller() {
    bindGroup("#methodTabs .method-tab", "data-method", function (v) { state.method = v; });
    bindGroup("#osChips .chip", "data-os", function (v) { state.os = v; });
    bindGroup("#deliveryChips .chip", "data-delivery", function (v) { state.delivery = v; });

    bindOpt("optNpxGithub", "npxGithub");
    bindOpt("optNpmGithub", "npmGithub");
    bindOpt("optNpmStart", "npmStart");
    bindOpt("optTest", "test");
    bindOpt("optGates", "gates");
    bindOpt("optSoak", "soak");
  }

  function fallbackCopy(text, done) {
    var area = document.createElement("textarea");
    area.value = text;
    area.setAttribute("readonly", "");
    area.style.position = "fixed";
    area.style.top = "-1000px";
    document.body.appendChild(area);
    area.select();
    try { document.execCommand("copy"); } catch (e) { /* ignore */ }
    document.body.removeChild(area);
    done();
  }

  function copyText(text, button, labelMode) {
    function done() {
      if (!button) return;
      if (labelMode === "card") {
        var em = button.querySelector("em");
        var orig = button.getAttribute("data-copy") || "";
        if (em) em.textContent = state.lang === "zh" ? "已复制 ✓" : "Copied ✓";
        button.classList.add("copied");
        clearTimeout(button._copyTimer);
        button._copyTimer = setTimeout(function () {
          if (em) em.textContent = orig;
          button.classList.remove("copied");
        }, 1600);
        return;
      }
      var original = button.textContent;
      button.textContent = state.lang === "zh" ? "已复制" : "Copied";
      button.classList.add("copied");
      setTimeout(function () {
        button.textContent = original;
        button.classList.remove("copied");
      }, 1400);
    }

    if (navigator.clipboard && navigator.clipboard.writeText) {
      navigator.clipboard.writeText(text).then(done, function () { fallbackCopy(text, done); });
    } else {
      fallbackCopy(text, done);
    }
  }

  function bindCopy() {
    var installBtn = document.getElementById("copyInstall");
    if (installBtn) {
      installBtn.addEventListener("click", function () {
        var codeEl = document.getElementById("installCode");
        copyText(codeEl ? codeEl.textContent : "", installBtn, "btn");
      });
    }

    var contactBtns = document.querySelectorAll(".contact-copy[data-copy]");
    for (var j = 0; j < contactBtns.length; j++) {
      contactBtns[j].addEventListener("click", function () {
        copyText(this.getAttribute("data-copy") || "", this, "card");
      });
    }
  }

  function bindLightbox() {
    var box = document.getElementById("lightbox");
    var img = document.getElementById("lightboxImg");
    var cap = document.getElementById("lightboxCaption");
    var closeBtn = document.getElementById("lightboxClose");
    var backdrop = document.getElementById("lightboxBackdrop");
    if (!box || !img) return;

    function open(src, title) {
      img.src = src;
      img.alt = title || "";
      if (cap) cap.textContent = title || "Preview";
      box.classList.add("open");
      box.setAttribute("aria-hidden", "false");
    }

    function close() {
      box.classList.remove("open");
      box.setAttribute("aria-hidden", "true");
    }

    var zoomables = document.querySelectorAll("[data-zoom-src]");
    for (var i = 0; i < zoomables.length; i++) {
      zoomables[i].addEventListener("click", function () {
        open(this.getAttribute("data-zoom-src"), this.getAttribute("data-zoom-title"));
      });
    }

    if (closeBtn) closeBtn.addEventListener("click", close);
    if (backdrop) backdrop.addEventListener("click", close);
    document.addEventListener("keydown", function (ev) {
      if (ev.key === "Escape" && box.classList.contains("open")) close();
    });
  }

  function applyTheme(theme) {
    document.documentElement.setAttribute("data-theme", theme === "light" ? "light" : "dark");
    store("magpie_deck.theme", theme);
  }

  function initTheme() {
    var saved = load("magpie_deck.theme");
    if (saved === "light" || saved === "dark") {
      applyTheme(saved);
    } else if (window.matchMedia && window.matchMedia("(prefers-color-scheme: light)").matches) {
      applyTheme("light");
    } else {
      applyTheme("dark");
    }

    var btn = document.getElementById("themeToggle");
    if (btn) {
      btn.addEventListener("click", function () {
        var current = document.documentElement.getAttribute("data-theme");
        applyTheme(current === "light" ? "dark" : "light");
      });
    }
  }

  function boot() {
    initTheme();
    bindInstaller();
    bindCopy();
    bindLightbox();

    var langBtn = document.getElementById("langToggle");
    if (langBtn) {
      langBtn.addEventListener("click", function () {
        applyLang(state.lang === "zh" ? "en" : "zh");
      });
    }

    var savedLang = load("magpie_deck.lang");
    applyLang(savedLang === "zh" ? "zh" : "en");
  }

  if (document.readyState === "loading") {
    document.addEventListener("DOMContentLoaded", boot);
  } else {
    boot();
  }
})();
