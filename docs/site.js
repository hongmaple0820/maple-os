(function () {
  var REPO = "https://github.com/hongmaple0820/maple-os";

  var I18N = {
    en: {
      navFeatures: "Features",
      navShowcase: "Showcase",
      navPackages: "Architecture",
      navInstall: "Install",
      navCommunity: "Community",
      navMasterGroup: "Master",
      navMasterAiNews: "AI News ↗",
      navMasterBlog: "Blog ↗",
      navMasterSoftware: "Software ↗",
      navSponsors: "Sponsors",
      navWorksMatrix: "Works Matrix",
      navFriends: "Friends",
      heroEyebrow: "v3.0.0 · Pure Rust Microkernel · Native MCP Gateway · Tauri 2 · Android Companion",
      heroTitle: "One Native Cross-Device Workstation for Multi-Agent Orchestration, Approvals, Offline Voice & Desktop Pets",
      heroLead: "Monitor real Claude Code, Codex, OpenCode, Gemini CLI, Qwen, and DSH sessions with strict truth honesty, govern SCALE workflows and native MCP tools, and enforce monotonic approval fences across Desktop, Android Companion & Floating Pet, Wrist Wearables, and WeCom/Feishu/DingTalk/QQ IM bots—without ever touching your API keys or provider configs.",
      heroCta: "Install v3.0.0",
      heroSdk: "Plugin & PetPack SDK",
      heroRepo: "Releases on GitHub",
      stat1: "Pure Rust Workspace (:3478)",
      stat2: "Scanners & Agent Registry",
      stat3: "Wearable & IM Breaker",
      stat4: "NSIS · MSI · DMG · AppImage",
      featTitle: "Complete v3.0.0 Capabilities",
      featSub: "Zero fake data, zero model provider interference, strict honesty gates, and sandboxed extensibility.",
      f1Title: "Strict Truth Honesty & 108+ Agents",
      f1Body: "Heuristics from mtime always stay unknown; unpriced models show null (—) rather than fake $0.00; 27 client scanners sync WSL automatically.",
      f2Title: "Tauri 2 Cockpit, 4-Mode HUD & Pet Stage",
      f2Body: "Dual compact click-through windows, 0-fps idle 6-pet stage with paper-plane handoffs & PetPack v1, Focus Shield, and 3D Thermal Handover Receipt 2.0.",
      f3Title: "Pinned-TLS Ed25519 Multi-PC Mesh",
      f3Body: "Auto-discovers Tailscale & LAN peers with TOFU SHA-256 certificate pinning, #pair= QR fragments, and sub-300ms cross-node ask resolution.",
      f4Title: "Flutter Mobile & Tier-1/2 Wearables",
      f4Body: "Live multi-PC approvals, remote PTY terminal, Android KeepAlive + MessagingStyle quick replies, and Xiaomi Vela / HarmonyOS / watchOS companion UIs.",
      f5Title: "Lazy T3 Workbench (0.0 MB Idle)",
      f5Body: "Activates on demand for Git Worktrees, hidden Git Ref turn checkpoints, line Diff, native auth CLI launch, and portable-pty xterm.js streaming.",
      f6Title: "IM Bot Bus & Plugin SDK v2",
      f6Body: "WeCom/WeChat KF AES-256-CBC, Feishu Event v2, DingTalk HMAC-SHA256, QQ OneBot v11/Official WS, DM /bind allowlists, 6 MCP companion Skills & @magpie-deck/plugin-sdk.",
      showTitle: "Live v3.0.0 Visual Showcase",
      showSub: "Obsidian & Ceramic cockpit themes, compact HUD, multi-pet stage, Pinned-TLS Mesh, and Lazy T3 Workbench (click to zoom).",
      capCockpitDark: "Obsidian Dark Cockpit · Multi-PC & Approvals",
      capCockpitLight: "Ceramic Light · Quotas & 3D Receipt 2.0",
      capHudStage: "Compact HUD & Multi-Pet Collaboration Stage",
      capMeshWorkbench: "Lazy T3 Workbench · PTY · Checkpoints · IM Bus",
      pkgTitle: "Cargo Workspace & Multi-Platform Apps",
      pkgSub: "15 modular Rust crates + native Tauri desktop, Flutter & Kotlin Android Companion, wearables, and community SDK.",
      colLayer: "Module / Path",
      colKind: "Kind",
      colRole: "Responsibility",
      pTruth: "Honesty invariants, 7-state arbiter, monotonic fence & contract schemas",
      pScanners: "27-client scanners, 108+ registry, null-safe usage ledger & reset radar",
      pCore: "magpie-deckd Axum HTTP/SSE daemon (:3478), SQLite WAL & magpie-hud bridge",
      pPets: "6-pet physics, PetPack v1 loader, stdio-jsonrpc & connect-src 'none' UI slots",
      pMesh: "Tailscale/LAN Pinned-TLS WSS (:3479), <512B wrist frames & rk>=2 breaker",
      pImWb: "Lazy T3 PTY/Worktrees/Git Checkpoints & WeCom/QQ/Bilibili IM Bus",
      pDesktop: "Native Windows/macOS/Linux installers, React 19 UI & @magpie-deck/plugin-sdk",
      pMobile: "Flutter client, Vela/Harmony/watchOS companion UIs & CF Worker webhook relay",
      instTitle: "4 Installation Methods & Quick Build",
      instSub: "Switch between Native Installers, Package Managers, Portable ZIP, or Building & Testing from Source.",
      tabInstaller: "Native Installer",
      tabInstallerSub: "Zero Node.js runtime needed",
      tabPm: "winget / Homebrew",
      tabPmSub: "Automated updates",
      tabPortable: "Offline Portable ZIP",
      tabPortableSub: "Extract & run cleanly",
      tabSource: "Build from Source",
      tabSourceSub: "Full Rust & compliance gates",
      lblPlatform: "Platform / Scope",
      lblSourceOpts: "Source Verification Options",
      cmdLabel: "Command / Release Artifact",
      copyBtn: "Copy",
      extraInstallerWin: "Download MapleOS_3.0.0_x64-setup.exe (NSIS with Add/Remove uninstall & optional data cleanup) or .msi.",
      extraInstallerMac: "Download MapleOS_3.0.0_aarch64.dmg (Apple Silicon) or MapleOS_3.0.0_x64.dmg (Intel) from GitHub Releases and drag to /Applications.",
      extraInstallerLinux: "Download .AppImage or .deb from GitHub Releases (requires WebKitGTK 4.1 on Ubuntu/Debian).",
      extraPmWin: "Installs Windows NSIS release directly via winget with zero Node.js dependency.",
      extraPmUnix: "Installs the native Tauri 2 package cleanly via Homebrew.",
      extraPortable: "Self-contained archive bundling magpie-deck.exe + magpie-deckd.exe; non-destructively migrates ~/.magpie-agents.",
      extraSource: "Compiles cockpit-ui, runs all 15 Rust crates, honesty & compliance gates, plus plugin-sdk & wear-vela tests.",
      comTitle: "Knowledge Planet, Voluntary Support & Author",
      comSub: "Maintained by 鸿枫 (hongmaple). Noncommercial Community License v1.0; commercial licensing & learning community kept cleanly separated.",
      planetTag: "Knowledge Planet · ¥99/year",
      planetHost: "Owner: 夏韵鸿枫 / 鸿枫 · Deep Agent Engineering Community",
      perk1: "Exclusive skill packs & config templates",
      perk2: "Deep real-world case study breakdowns",
      perk3: "1v1 Q&A with community experts",
      perk4: "Early access to new features",
      planetBoundary: "Learning community membership is personal technical sharing and is NOT equivalent to a commercial software license.",
      planetBtn: "Join 枫琳agent社群",
      voluntaryTag: "Voluntary Support & WeChat OA",
      sponsorTitle: "Voluntary Sponsor & WeChat Official Account 「鸿枫技术栈」",
      sponsorDesc: "Tips are completely voluntary and do not change Community License v1.0 noncommercial rights.",
      lblAuthorSite: "Author & Website",
      lblEmail: "Commercial Licensing Email",
      lblWx: "WeChat / QQ",
      lblQqGroup: "Tech QQ Group (Tech Only)",
      commNote: "QQ group 628043364 is strictly for technical discussion; please contact Email (2496155694@qq.com), Website, WeChat (mapleCx330), or QQ (2496155694) for commercial licensing.",
      licOkTitle: "Allowed Free Use (Noncommercial)",
      licOk1: "Personal coding workstation, learning, academic research & local multi-agent orchestration.",
      licOk2: "Open-source plugin & PetPack v1 creation adhering to attribution notices.",
      licCommTitle: "Commercial Licensing & Clean-Room",
      licComm1: "Enterprise / commercial redistribution requires paid authorization via 2496155694@qq.com.",
      licComm2: "Strict AGPL-3.0 clean-room isolation (zero code/assets from Coopanion, Cortico, or wechat-download-api).",
      attrText: "Built cleanly with architectural inspiration from Apache-2.0 / MIT ecosystems (agent-hud-open, t3code, usage-float) and companion integration with Magpie Plugin Pack (magpie-hud)."
    },
    zh: {
      navFeatures: "核心能力",
      navShowcase: "界面实拍",
      navPackages: "架构矩阵",
      navInstall: "安装方式",
      navCommunity: "社群与赞赏",
      navMasterGroup: "主站",
      navMasterAiNews: "AI 资讯 ↗",
      navMasterBlog: "博客 ↗",
      navMasterSoftware: "软件推荐 ↗",
      navSponsors: "赞助商",
      navWorksMatrix: "作品矩阵",
      navFriends: "友情链接",
      heroEyebrow: "v3.0.0 · 纯 Rust 微内核 · 原生 MCP 网关 · Tauri 2 · Android 伴侣",
      heroTitle: "面向极客的多 Agent 实时指挥工作站、灵动 HUD、多桌宠离线语音与跨端审批中枢",
      heroLead: "以严格真值诚实性实时观测本机 Claude Code、Codex、OpenCode、Gemini CLI、Qwen 与 DSH 会话，打通桌面端、Android 悬浮桌宠伴侣、手环/手表及企微/飞书/钉钉/QQ 机器人单调栅栏审批——全程绝不触碰你的模型配置与 API Key。",
      heroCta: "安装 v3.0.0",
      heroSdk: "插件与桌宠 SDK",
      heroRepo: "前往 GitHub Releases",
      stat1: "纯 Rust 微内核 (:3478)",
      stat2: "扫描器与 Agent 注册表",
      stat3: "腕端帧上限与高危熔断",
      stat4: "原生安装包全平台覆盖",
      featTitle: "v3.0.0 全栈能力闭环",
      featSub: "零写死假数据、零模型供应商干涉、严格诚实性门禁与最小权限沙箱扩展。",
      f1Title: "7 态真值诚实性与 108+ Agent",
      f1Body: "仅凭 mtime 启发式强制保持 unknown；未收录价格保持 null（—）绝不伪造 $0.00；27 类扫描器自动同步 WSL。",
      f2Title: "Tauri 2 驾驶舱、四态 HUD 与桌宠带",
      f2Body: "双紧凑可穿透透明窗、空闲 0 fps 6 只桌宠纸飞机协作与 PetPack v1、心流护盾与 3D 热敏交接小票 2.0。",
      f3Title: "Pinned-TLS Ed25519 多 PC 穿透网",
      f3Body: "自动识别 Tailscale 与局域网节点，固定叶证书指纹 TOFU 防降级、#pair= 二维码配对与 <300ms 跨机同步消卡。",
      f4Title: "Flutter 原生手机端与手环 Tier-1/2",
      f4Body: "支持多机聚合审批、远程 PTY 交互终端、Android 前台保活 + 通知快捷回复，以及小米 Vela / 鸿蒙 / watchOS 伴侣。",
      f5Title: "按需懒加载 T3 工作台（空闲 0 MB）",
      f5Body: "打开即用 Git Worktree 并发舱、隐藏 Git Ref 无污染回合快照、行级 Diff、零干涉启动本机 CLI 与 portable-pty 终端。",
      f6Title: "IM 机器人总线与社区插件 SDK",
      f6Body: "企微/微信客服 AES-256-CBC 加密回调、QQ OneBot v11 / 官方 WS、私聊 /bind 白名单、B 站弹幕桌宠隔离与插件 SDK。",
      showTitle: "v3.0.0 实机界面一览",
      showSub: "Obsidian 深岩与 Ceramic 釉白双态界面、四态灵动 HUD、多桌宠协作舞台与 T3 工作台（点击大图灯箱查看）。",
      capCockpitDark: "Obsidian 深岩驾驶舱 · 多机节点与审批",
      capCockpitLight: "Ceramic 釉白主题 · 额度与 3D 热敏小票 2.0",
      capHudStage: "灵动顶部 HUD 与底部多桌宠协作带",
      capMeshWorkbench: "T3 懒加载工作台 · PTY 终端 · 检查点 · IM 总线",
      pkgTitle: "Cargo 工作区与多端应用矩阵",
      pkgSub: "15 个模块化 Rust Crate + 原生 Tauri 桌面端、Flutter & Kotlin Android 伴侣、穿戴端与插件 SDK。",
      colLayer: "模块 / 路径",
      colKind: "类型",
      colRole: "职责说明",
      pTruth: "诚实性铁律、7 态事件折叠仲裁、单调 fenceToken 与共享协议契约",
      pScanners: "27 类本地扫描器、108+ Agent 发现、零伪造额度账簿与重置雷达",
      pCore: "magpie-deckd Axum HTTP/SSE 守护进程 (:3478)、SQLite WAL 与 magpie-hud 桥接",
      pPets: "6 宠物理碰撞斥力场、PetPack v1 透明视频加载与 stdio-jsonrpc 沙箱插件宿主",
      pMesh: "Tailscale/LAN Pinned-TLS WSS (:3479)、<512B 手环帧与 rk>=2 高危熔断",
      pImWb: "按需 T3 PTY/Worktree/隐藏 Ref 检查点与企微/QQ/B 站 IM 机器人总线",
      pDesktop: "Windows/macOS/Linux 原生安装包、React 19 驾驶舱与 @magpie-deck/plugin-sdk",
      pMobile: "Flutter 手机客户端、Vela/鸿蒙/watchOS 腕端应用与 Cloudflare Worker 透传脚本",
      instTitle: "4 种安装方式与快速构建",
      instSub: "自由切换原生图形安装器、winget/brew 包管理器、离线便携包或从源码编译验收。",
      tabInstaller: "原生安装包",
      tabInstallerSub: "用户零 Node.js 环境依赖",
      tabPm: "包管理器安装",
      tabPmSub: "支持命令行自动升级",
      tabPortable: "离线便携包 (.zip)",
      tabPortableSub: "免安装解压即用",
      tabSource: "源码构建与测试",
      tabSourceSub: "运行全量单测与合规门禁",
      lblPlatform: "目标系统 / 构建范围",
      lblSourceOpts: "源码验证选项",
      cmdLabel: "安装命令 / 发行包说明",
      copyBtn: "复制",
      extraInstallerWin: "推荐：从 Releases 下载 MapleOS_3.0.0_x64-setup.exe（NSIS 图形安装器，支持应用与功能卸载）或 .msi。",
      extraInstallerMac: "下载 MapleOS_3.0.0_aarch64.dmg（Apple Silicon）或 MapleOS_3.0.0_x64.dmg（Intel）拖入「应用程序」即可运行。",
      extraInstallerLinux: "下载 .AppImage 或 .deb 包运行（Ubuntu/Debian 需系统带有 WebKitGTK 4.1）。",
      extraPmWin: "通过 Windows winget 一键安装发行版，无需预装 Node.js。",
      extraPmUnix: "通过 Homebrew 一键安装原生 Tauri 2 桌面应用。",
      extraPortable: "单压缩包内嵌 magpie-deck.exe 与 magpie-deckd.exe，首次启动自动无损迁移旧版 ~/.magpie-agents。",
      extraSource: "构建 cockpit-ui、运行 15 个 Rust Crate 全量测试、诚实性与合规门禁及插件/穿戴单测。",
      comTitle: "知识星球、自愿赞赏与作者联系",
      comSub: "由 鸿枫 (hongmaple) 开发维护。开源核心采用非商用 Community License v1.0，知识星球与商业授权严格区分边界。",
      planetTag: "知识星球 · ¥99/年",
      planetHost: "星主：夏韵鸿枫 / 鸿枫 · 个人高阶实战交流社群",
      perk1: "专属技能包和配置模板",
      perk2: "深度实战案例拆解",
      perk3: "社区专家 1v1 答疑",
      perk4: "新功能优先体验权",
      planetBoundary: "声明：知识星球「枫琳agent社群」为个人进阶技术学习社群，不等同于企业或团队商业授权。",
      planetBtn: "加入「枫琳agent社群」",
      voluntaryTag: "自愿赞赏 & 微信公众号",
      sponsorTitle: "自愿赞赏与微信公众号「鸿枫技术栈」",
      sponsorDesc: "赞赏完全自愿，不影响社区版在非商用许可条款下的任何使用权利。",
      lblAuthorSite: "作者与个人官网",
      lblEmail: "商业授权邮箱",
      lblWx: "微信与 QQ",
      lblQqGroup: "技术交流 QQ 群（仅限技术交流）",
      commNote: "QQ 群 628043364 仅限技术交流；商业授权请走邮箱 (2496155694@qq.com)、官网 (https://scale-os.hongmaple.top/) 或联系作者微信 (mapleCx330) / QQ (2496155694)。",
      licOkTitle: "免费非商用范围",
      licOk1: "个人工作站研发、学习研究与本地多 Agent 协同监督。",
      licOk2: "基于 @magpie-deck/plugin-sdk 与 PetPack v1 开发开源扩展并保留署名声明。",
      licCommTitle: "商业授权与洁净室隔离",
      licComm1: "企业、团队内部商业部署或商用分发请致信 2496155694@qq.com 获取授权。",
      licComm2: "严格保持 AGPL-3.0 洁净室隔离（零拷贝 Coopanion、Cortico 与 wechat-download-api 代码或资产）。",
      attrText: "向 Apache-2.0 / MIT 开源社区生态（agent-hud-open、t3code、usage-float）与 Magpie Plugin Pack（magpie-hud）致谢。"
    }
  };

  var state = {
    lang: "en",
    method: "installer",
    os: "win",
    opts: {
      cargo: true,
      gates: true,
      tauri: false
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
    if (state.method === "installer") {
      if (state.os === "win") {
        return [
          "# Download from " + REPO + "/releases/tag/v3.0.0",
          ".\\MapleOS_3.0.0_x64-setup.exe   # NSIS installer (or .msi)",
          "# Zero Node.js dependency · Native tray, autostart & clean uninstall"
        ].join("\n");
      }
      if (state.os === "mac") {
        return [
          "# Download from " + REPO + "/releases/tag/v3.0.0",
          "open 'MapleOS_3.0.0_aarch64.dmg'   # or MapleOS_3.0.0_x64.dmg"
        ].join("\n");
      }
      return [
        "# Download from " + REPO + "/releases/tag/v3.0.0",
        "chmod +x MapleOS_3.0.0_amd64.AppImage && ./MapleOS_3.0.0_amd64.AppImage"
      ].join("\n");
    }

    if (state.method === "pm") {
      if (state.os === "win") {
        return "winget install hongmaple.MapleOS";
      }
      if (state.os === "mac") {
        return "brew install --cask hongmaple0820/tap/maple-os";
      }
      return "# Install .deb or .AppImage via GitHub Releases\nsudo dpkg -i MapleOS_3.0.0_amd64.deb";
    }

    if (state.method === "portable") {
      if (state.os === "win") {
        return [
          "# Download & extract MapleOS-v3.0.0-win-x64-portable.zip",
          "Expand-Archive .\\MapleOS-v3.0.0-win-x64-portable.zip -DestinationPath .\\MapleOS",
          ".\\MapleOS\\magpie-deck.exe"
        ].join("\n");
      }
      return [
        "tar -xzf MapleOS-v3.0.0-portable.tar.gz",
        "./magpie-deck"
      ].join("\n");
    }

    var lines = [
      "git clone " + REPO + ".git",
      "cd maple-os",
      "npm --prefix apps/cockpit-ui ci && npm --prefix apps/cockpit-ui run build"
    ];
    if (state.opts.cargo) lines.push("cargo test --workspace");
    if (state.opts.gates) {
      lines.push("npm run check:honesty");
      lines.push("npm run check:compliance");
    }
    if (state.opts.tauri) {
      lines.push("npx --prefix apps/cockpit-ui tauri build");
      lines.push("node --test packages/plugin-sdk/test/sdk.test.mjs");
      lines.push("node --test apps/wear-vela/test/protocol.test.mjs");
    }
    return lines.join("\n");
  }

  function renderInstall() {
    var srcPanel = document.getElementById("panelSource");
    if (srcPanel) {
      if (state.method === "source") srcPanel.classList.remove("hidden");
      else srcPanel.classList.add("hidden");
    }
    var codeEl = document.getElementById("installCode");
    if (codeEl) codeEl.textContent = buildCommand();

    var dict = I18N[state.lang];
    var extra = document.getElementById("installExtra");
    if (extra) {
      if (state.method === "installer") {
        extra.textContent =
          state.os === "win"
            ? dict.extraInstallerWin
            : state.os === "mac"
              ? dict.extraInstallerMac
              : dict.extraInstallerLinux;
      } else if (state.method === "pm") {
        extra.textContent = state.os === "win" ? dict.extraPmWin : dict.extraPmUnix;
      } else if (state.method === "portable") {
        extra.textContent = dict.extraPortable;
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
    bindOpt("optCargo", "cargo");
    bindOpt("optGates", "gates");
    bindOpt("optTauri", "tauri");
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

  var syncNavOverflowRef = null;

  function initMobileNav() {
    var header = document.getElementById("siteHeader") || document.querySelector(".site-header");
    var nav = document.getElementById("siteNav");
    var toggle = document.getElementById("navToggle");
    if (!header || !nav || !toggle) return;

    function setOpen(open) {
      nav.classList.toggle("is-open", open);
      toggle.setAttribute("aria-expanded", open ? "true" : "false");
    }

    function syncNavOverflow() {
      var wasOpen = nav.classList.contains("is-open");
      if (window.innerWidth <= 760) {
        header.classList.add("is-nav-compact");
        return;
      }
      header.classList.remove("is-nav-compact");
      nav.classList.remove("is-open");
      var overflows = nav.scrollWidth > nav.clientWidth + 1;
      header.classList.toggle("is-nav-compact", overflows);
      if (!overflows) setOpen(false);
      else if (wasOpen) setOpen(true);
    }

    syncNavOverflowRef = syncNavOverflow;

    toggle.addEventListener("click", function (ev) {
      ev.stopPropagation();
      setOpen(!nav.classList.contains("is-open"));
    });

    nav.addEventListener("click", function (ev) {
      if (ev.target && ev.target.closest("a")) setOpen(false);
    });

    document.addEventListener("click", function (ev) {
      if (nav.classList.contains("is-open") && !nav.contains(ev.target) && !toggle.contains(ev.target)) {
        setOpen(false);
      }
    });

    document.addEventListener("keydown", function (ev) {
      if (ev.key === "Escape" && nav.classList.contains("is-open")) {
        setOpen(false);
        toggle.focus();
      }
    });

    window.addEventListener("resize", syncNavOverflow);
    if (document.fonts && document.fonts.ready) {
      document.fonts.ready.then(syncNavOverflow);
    }
    syncNavOverflow();
  }

  function boot() {
    initTheme();
    initMobileNav();
    bindInstaller();
    bindCopy();
    bindLightbox();

    var langBtn = document.getElementById("langToggle");
    if (langBtn) {
      langBtn.addEventListener("click", function () {
        applyLang(state.lang === "zh" ? "en" : "zh");
        if (syncNavOverflowRef) syncNavOverflowRef();
      });
    }

    var savedLang = load("magpie_deck.lang");
    applyLang(savedLang === "zh" ? "zh" : "en");
    if (syncNavOverflowRef) syncNavOverflowRef();
  }

  if (document.readyState === "loading") {
    document.addEventListener("DOMContentLoaded", boot);
  } else {
    boot();
  }
})();
