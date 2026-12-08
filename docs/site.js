/* Magpie Deck (鹊枢) static site — zero dependencies, works from file:// */
(function () {
  "use strict";

  var REPO_SLUG = "hongmaple0820/magpie-deck";
  var REPO = "https://github.com/" + REPO_SLUG;
  var RAW_BASE = "https://raw.githubusercontent.com/" + REPO_SLUG + "/main";
  var PKG = "@magpie-deck/daemon";

  var I18N = {
    en: {
      navFeatures: "Architecture",
      navPackages: "Packages",
      navInstall: "Install",
      navLicense: "License",
      navSponsor: "Community & Support",
      navFaq: "FAQ",

      heroEyebrow: "Node.js ≥ 22 ESM · Zero Provider Interference · AGPL-3.0 Clean-Room",
      heroTitle: "Cross-device multi-agent command deck",
      heroLede: "Unify fragmented coding agent sessions across desktops, phones, wearables, and IM bots into one falsifiable microkernel control plane — without ever touching your API keys, model providers, or prompt templates.",
      heroCta: "Get started",
      heroArch: "Explore M0 kernel",
      heroGithub: "View on GitHub",
      heroSite: "Author website",
      statRuntime: "Pure ESM + SQLite WAL",
      statMcp: "Packages &amp; Stage Shell",
      statDeps: "Third-party npm Deps",
      statFrame: "Wearable Compact Frames",

      featuresTitle: "Core Microkernel Architecture",
      featuresSub: "Six invariants keeping session telemetry honest, approvals atomic, and cross-device control safe.",
      f1Title: "Falsifiable Truth Engine",
      f1Body: "Every session declares <code>source.kind</code>. File <code>mtime</code> alone is strictly forced to <code>phase: \"unknown\"</code>, and unknown states require closed-set machine reason codes.",
      f2Title: "Monotonic Fence &amp; Circuit Breaker",
      f2Body: "SQLite atomic <code>fenceToken</code> rejects stale or replayed approvals with HTTP <code>409 FENCE_CONFLICT</code>; wearable &amp; IM surfaces block high/critical one-tap approve with <code>403</code>.",
      f3Title: "Honest Usage &amp; Quota Arbitration",
      f3Body: "Immutable event-time pricing snapshots keep unpriced models as <code>costUsd: null</code> and <code>costQuality: \"unknown\"</code>; quota arbitration prefers latest observation and <code>local-direct</code> ties.",
      f4Title: "Zero-Config P2P Mesh",
      f4Body: "Ed25519 host identity, Tailscale discovery, pairing secrets strictly in URL fragments (<code>#pair=...</code>), and mandatory <code>https://</code> / <code>wss://</code> anti-downgrade routing.",
      f5Title: "Dual-Tier Plugin Sandbox",
      f5Body: "Lazy activation across <code>builtin-worker</code> threads and isolated <code>community-sandbox</code> child processes with explicit permission &amp; <code>allowedHosts</code> enforcement.",
      f6Title: "Dual Non-Interference &amp; Clean-Room",
      f6Body: "Zero interference with Agent providers, API keys, or prompt templates; built cleanly with zero AGPL-3.0 code or assets from <code>Coopanion</code> or <code>wechat-download-api</code>.",

      packagesTitle: "M0–M5 Full Workspace Topology",
      packagesSub: "19 zero-build ESM packages + Rust desktop stage shell across Core, HUD/Pets, Workbench, P2P Mesh, Wearables, and IM Bot Bus.",
      thPkg: "Package",
      thPath: "Workspace Path",
      thRole: "Core Responsibilities",
      pkgContracts: "Enums, session/ask/manifest/lock/mesh/PetPack validators, &lt;512B wearable frames, 10 MCP schemas, SQLite DDL",
      pkgI18n: "Native <code>en</code> / <code>zh</code> dictionaries, interpolation, wearable compact templates &amp; IM approval cards",
      pkgSdk: "<code>definePlugin</code>, permission guards, restricted capability proxy (<code>PermissionDeniedError</code>), <code>createTestHostStub</code>",
      pkgCore: "<code>node:sqlite</code> WAL storage, <code>RingBuffer</code>, <code>TruthEngine</code>, <code>ApprovalGate</code>, <code>UsageLedger</code>, <code>MeshNode</code>, <code>PluginHost</code>",
      pkgDaemon: "<code>magpie-deckd</code>, atomic <code>daemon.lock</code>, IPC/Mesh auth, HTTP+SSE events, 10 MCP &amp; Wearable/IM/Workbench routes",
      pkgMeshPets: "Tailscale/mDNS P2P mesh delta sync, Ed25519 pairing, 1D repulsion pet physics &amp; PaperPlane dialogue",
      pkgDesktop: "Rust/WebView2 transparent stage shell, 4 HUD modes, 3D Handover Receipt 2.0 &amp; OBS stealth theater",
      pkgMobileWear: "RN client, biometric high-risk confirm, Xiaomi Vela, Huawei Wear Engine &amp; Apple Watch companion",
      pkgPlugins: "HUD Stage, lazy T3 Workbench, Wearable Bridge, IM Bot Bus (WeCom/QQ/Bilibili), 29 Scanners, Intel Radar &amp; Sandbox Demo",

      installTitle: "Interactive Install &amp; Verification",
      installSub: "Four installation modes: npx zero-install, npm global CLI, GitHub Releases offline ZIP + script, or build from source.",
      mNpxTitle: "npx Zero-Install",
      mNpxSub: "Run directly without cloning",
      mNpmTitle: "npm Global CLI",
      mNpmSub: "Permanent magpie-deckd binary",
      mGhTitle: "GitHub Releases / Offline ZIP",
      mGhSub: "Offline ZIP + platform script",
      mSrcTitle: "Build from Source (M0)",
      mSrcSub: "Clone, test &amp; run all gates",
      installOs: "1. Operating system",
      installNpxOpts: "2. Source channel",
      optNpxGithub: "Use GitHub repo target (M0 preview before npm publish)",
      installNpmOpts: "2. Global CLI options",
      optNpmGithub: "Install directly from GitHub via npm",
      optNpmStart: "Print magpie-deckd startup check",
      installOfflineMode: "2. Delivery mode",
      delivOffline: "Offline Release ZIP",
      delivOnline: "Online Script",
      installOptions: "2. Verification gates",
      optTest: "Run workspace tests (npm test)",
      optGates: "Run honesty &amp; compliance gates",
      optSoak: "Run handshake smoke &amp; soak tests",
      codeTitle: "Terminal",
      copy: "Copy",
      extraNpx: "M0 preview runs directly against Node.js >= 22 without third-party runtime dependencies.",
      extraNpm: "Global install exposes the magpie-deckd daemon command and stores runtime state in ~/.magpie-deck (or MAGPIE_DECK_HOME).",
      extraGhOffline: "Download the platform archive + SHA256SUMS.txt from GitHub Releases for air-gapped installation.",
      extraGhOnline: "Fetch and verify the installer script directly from the upstream GitHub repository.",
      extraSource: "Recommended during M0: clone and execute all unit tests, honesty invariants, compliance checks, handshake smoke, and compressed soak tests.",

      licenseTitle: "Magpie Deck Community License v1.0",
      licenseSub: "Noncommercial use is free. Commercial use requires a prior written paid license from the author.",
      licFreeTitle: "✅ Free for noncommercial use",
      licFree1: "Personal study, research, experiments, and hobby projects",
      licFree2: "Classroom teaching and qualified nonprofit organizations",
      licFree3: "Non-profit public demos, forks, and custom extensions",
      licPaidTitle: "💼 Commercial use requires a license",
      licPaid1: "Selling, paid SaaS, paid remote relays, or bundling into paid products",
      licPaid2: "Ad/donation revenue sharing, paid courses, or commercial consulting",
      licPaid3: "Production deployment by any company or commercial organization",
      licAttr: "Mandatory attribution — keep the LICENSE file and credit the original author and upstream repository in at least two prominent places.",
      readLicense: "Read the full license",
      requestLicense: "Request a commercial license",

      sponsorTitle: "Community &amp; Sponsorship",
      sponsorSub: "Voluntary sponsorship, Knowledge Planet learning community, and direct author contacts.",
      sponsorCardPill: "Voluntary",
      sponsorCardTitle: "Voluntary Sponsorship",
      sponsorCardDesc: "Completely voluntary — never affects your rights under the noncommercial license.",
      sponsorWechat: "WeChat Pay",
      sponsorAlipay: "Alipay",
      qrZoomHint: "Scan with WeChat · Click to zoom",
      qrZoomHintAli: "Scan with Alipay · Click to zoom",
      qrZoomHintZsxq: "Scan to join · Click to zoom",
      planetPill: "¥99 / year",
      planetTitle: "Knowledge Planet · 枫琳agent社群",
      planetDesc: "Owner: 夏韵鸿枫 / 鸿枫 · Grow together with serious AI coding developers.",
      planetPerk1: "Exclusive skill packs &amp; config templates",
      planetPerk2: "Deep real-world case study breakdowns",
      planetPerk3: "1v1 Q&amp;A with community experts",
      planetPerk4: "Early access to new features",
      planetCommunityName: "枫琳agent社群",
      planetBoundary: "Note: Knowledge Planet is a personal/developer learning community and is NOT equivalent to a commercial license; commercial licensing must be arranged separately via email or website.",
      planetCta: "Join Knowledge Planet ↗",

      contactEmail: "Email (Commercial)",
      contactWechat: "WeChat (Click to copy)",
      contactPersonalQq: "QQ (Click to copy)",
      contactSite: "Author Website",
      contactQq: "QQ Group (Tech only)",
      contactPlanet: "Knowledge Planet",
      qqNote: "QQ Group 628043364 is for technical discussion only — for commercial licensing use email (2496155694@qq.com), the author website (https://scale-os.hongmaple.top/), or contact the author via WeChat (mapleCx330) / QQ (2496155694).",

      faqTitle: "FAQ",
      faq1Q: "Does Magpie Deck read or modify my Agent API keys or model providers?",
      faq1A: "Never. Magpie Deck enforces a strict dual non-interference rule: it never reads, modifies, or hosts any Agent's model provider, API key, prompt template, or gateway routing.",
      faq2Q: "Why does mtime-only detection force phase to \"unknown\"?",
      faq2A: "File modification timestamps cannot prove whether an agent is actively running or waiting. Magpie Deck treats falsifiable telemetry as a hard gate — mtime-only sessions always report phase: \"unknown\".",
      faq3Q: "Does Knowledge Planet membership include a commercial license?",
      faq3A: "No. Knowledge Planet (枫琳agent社群) is a personal and developer learning community. Commercial deployments require a separate written license obtained via email (2496155694@qq.com) or https://scale-os.hongmaple.top/.",

      footerNote: "Cross-device multi-agent command deck &amp; zero-interference microkernel. Built by 鸿枫 (hongmaple).",
      footerPlanet: "Knowledge Planet",
      contactEmailLink: "Email"
    },
    zh: {
      navFeatures: "核心架构",
      navPackages: "包拓扑",
      navInstall: "安装与验证",
      navLicense: "许可协议",
      navSponsor: "社群与赞赏",
      navFaq: "常见问题",

      heroEyebrow: "Node.js ≥ 22 纯 ESM · 双零干涉原则 · AGPL-3.0 洁净室隔离",
      heroTitle: "跨端多 Agent 实时指挥甲板",
      heroLede: "将分散在多台 PC、手机、智能手环与 IM 机器人中的编码 Agent 会话收束到同一个可证伪、高响应的微内核控制面——绝不触碰、修改或托管任何 API Key、模型供应商或 Prompt 模板。",
      heroCta: "快速开始",
      heroArch: "查看 M0 内核",
      heroGithub: "GitHub 仓库",
      heroSite: "作者官网",
      statRuntime: "纯 ESM + SQLite WAL",
      statMcp: "工作区包 + Rust 舞台壳",
      statDeps: "第三方 npm 运行时依赖",
      statFrame: "手环精简协议帧上限",

      featuresTitle: "微内核核心架构不变量",
      featuresSub: "六项硬性工程边界，确保会话状态诚实可证伪、审批并发原子安全、跨端协作零侵入。",
      f1Title: "可证伪真值引擎",
      f1Body: "每条会话强制声明 <code>source.kind</code>。仅有文件 <code>mtime</code> 时强制降级为 <code>phase: \"unknown\"</code>，未知状态必须携带闭集机器原因码。",
      f2Title: "单调幂等锁与高危熔断",
      f2Body: "SQLite 原子 <code>fenceToken</code> 对重放或过期审批返回 HTTP <code>409 FENCE_CONFLICT</code>；手环与 IM 渠道对 <code>high/critical</code> 指令禁放行（返回 <code>403</code>）。",
      f3Title: "诚实用量与多源额度仲裁",
      f3Body: "不可变事件时刻计价快照对未定价模型保持 <code>costUsd: null</code> 与 <code>costQuality: \"unknown\"</code>；同秒额度冲突优先本地直连源。",
      f4Title: "零配置 P2P 多机网格",
      f4Body: "Ed25519 持久设备身份、Tailscale 发现、配对令牌仅置于 URL Fragment（<code>#pair=...</code>），强制 <code>https://</code> / <code>wss://</code> 防降级。",
      f5Title: "双级懒加载插件沙箱",
      f5Body: "支持 <code>builtin-worker</code> 线程与隔离 <code>community-sandbox</code> 子进程按需唤醒，严格校验权限声明与 <code>allowedHosts</code> 白名单。",
      f6Title: "双零干涉与洁净室隔离",
      f6Body: "零读取/改写 Agent 模型供应商、API Key 或提示词模板；严守 AGPL-3.0 洁净室隔离，零复用 <code>Coopanion</code> 或 <code>wechat-download-api</code> 代码素材。",

      packagesTitle: "M0–M5 全景工作区拓扑",
      packagesSub: "19 个零构建 ESM 工作区包与 Rust 原生舞台壳，完整覆盖微内核、HUD/多桌宠、工作台、P2P 网格、穿戴端与 IM 机器人总线。",
      thPkg: "包名",
      thPath: "工作区路径",
      thRole: "核心职责",
      pkgContracts: "枚举常量、会话/审批/插件/锁/网格/PetPack 校验器、&lt;512B 手环紧凑帧、10 个 MCP 契约与 SQLite DDL",
      pkgI18n: "原生内置 <code>en</code> / <code>zh</code> 双语词典、插值格式化、手环极简摘要与 IM 审批卡片",
      pkgSdk: "<code>definePlugin</code>、权限检查、受限能力代理（<code>PermissionDeniedError</code>）、<code>createTestHostStub</code>",
      pkgCore: "<code>node:sqlite</code> WAL 五表存储、定长 <code>RingBuffer</code>、<code>TruthEngine</code>、<code>ApprovalGate</code>、<code>UsageLedger</code>、<code>MeshNode</code>、<code>PluginHost</code>",
      pkgDaemon: "<code>magpie-deckd</code>、原子 <code>daemon.lock</code>、IPC/Mesh 鉴权、HTTP+SSE 事件流、10 MCP 与工作台/手环/IM 路由",
      pkgMeshPets: "Tailscale/mDNS P2P 网格增量同步、Ed25519 配对、1D 排斥物理与多桌宠纸飞机协同剧本",
      pkgDesktop: "Rust/WebView2 透明舞台壳、HUD 四形态、3D 热敏交接小票 2.0 与 OBS 脱敏剧场",
      pkgMobileWear: "React Native 移动端、高危生物识别确认、小米 Vela、华为 Wear Engine 与 Apple Watch 伴侣微端",
      pkgPlugins: "HUD 舞台、按需 T3 工作台、穿戴端桥接、IM 机器人总线（企微/QQ/B站）、29 客户端扫描器、情报雷达与社区沙箱示例",

      installTitle: "交互式安装与验证",
      installSub: "覆盖 4 种标准方式：npx 免安装、npm 全局 CLI、GitHub Releases 离线 ZIP + 脚本、源码构建验证。",
      mNpxTitle: "npx 免安装直跑",
      mNpxSub: "无需克隆仓库直接启动",
      mNpmTitle: "npm 全局 CLI",
      mNpmSub: "永久安装 magpie-deckd 命令",
      mGhTitle: "GitHub Releases / 离线包",
      mGhSub: "离线 ZIP + 平台安装脚本",
      mSrcTitle: "源码构建与门禁（M0）",
      mSrcSub: "克隆并跑通全链路测试",
      installOs: "1. 操作系统",
      installNpxOpts: "2. 拉取渠道",
      optNpxGithub: "使用 GitHub 仓库目标（npm 正式发版前 M0 预览）",
      installNpmOpts: "2. 全局安装选项",
      optNpmGithub: "直接通过 npm 从 GitHub 安装",
      optNpmStart: "附带 magpie-deckd 启动检查命令",
      installOfflineMode: "2. 分发模式",
      delivOffline: "离线 Release ZIP",
      delivOnline: "在线脚本拉取",
      installOptions: "2. 门禁选项",
      optTest: "运行工作区单测（npm test）",
      optGates: "运行诚实性与开源合规门禁",
      optSoak: "运行握手冒烟与压缩浸泡测试",
      codeTitle: "终端命令",
      copy: "复制",
      extraNpx: "M0 预览阶段直接基于 Node.js >= 22 原生能力运行，零第三方运行时依赖。",
      extraNpm: "全局安装后可使用 magpie-deckd 启动守护进程，数据隔离存放在 ~/.magpie-deck（或 MAGPIE_DECK_HOME）。",
      extraGhOffline: "从 GitHub Releases 下载离线压缩包与 SHA256SUMS.txt 校验文件，支持断网部署。",
      extraGhOnline: "从上游 GitHub 仓库拉取并校验平台安装脚本。",
      extraSource: "M0 阶段推荐方式：克隆后即可一键运行全量单测、真值诚实性门禁、合规检查、握手冒烟与压缩浸泡验证。",

      licenseTitle: "Magpie Deck 社区许可协议 v1.0",
      licenseSub: "非商业用途免费；任何商业用途须事先联系作者获得书面授权并付费。",
      licFreeTitle: "✅ 非商业用途免费",
      licFree1: "个人学习、技术研究、实验与业余项目",
      licFree2: "课堂教学与合规非营利组织内部使用",
      licFree3: "不盈利的公开演示、Fork 与自定义扩展",
      licPaidTitle: "💼 商业用途须付费授权",
      licPaid1: "售卖、付费 SaaS、付费远程中继或打包进付费产品",
      licPaid2: "广告/打赏分成、收费培训课程或商业项目交付",
      licPaid3: "任何公司、企业或商业组织的生产环境部署",
      licAttr: "强制署名要求 —— 保留 LICENSE 文件，并在 README 与界面/发行说明等至少两处显著位置标注原作者与上游仓库。",
      readLicense: "查看完整协议",
      requestLicense: "申请商业授权",

      sponsorTitle: "知识星球与自愿赞赏",
      sponsorSub: "自愿赞赏支持、知识星球深度学习社群与作者直连方式。",
      sponsorCardPill: "完全自愿",
      sponsorCardTitle: "自愿赞赏支持",
      sponsorCardDesc: "赞赏完全自愿，不影响你依据非商业许可协议享有的任何权利。",
      sponsorWechat: "微信赞赏",
      sponsorAlipay: "支付宝赞赏",
      qrZoomHint: "微信扫码 · 点击放大",
      qrZoomHintAli: "支付宝扫码 · 点击放大",
      qrZoomHintZsxq: "扫码加入 · 点击放大",
      planetPill: "¥99 / 年",
      planetTitle: "知识星球 · 枫琳agent社群",
      planetDesc: "星主：夏韵鸿枫 / 鸿枫 · 与认真的 AI 编码开发者一起进阶成长。",
      planetPerk1: "专属技能包和配置模板",
      planetPerk2: "深度实战案例拆解",
      planetPerk3: "社区专家 1v1 答疑",
      planetPerk4: "新功能优先体验权",
      planetCommunityName: "枫琳agent社群",
      planetBoundary: "严正声明：知识星球为个人/开发者进阶学习社群，不等同于商业授权；商业授权须通过邮箱或官网单独联系作者签约。",
      planetCta: "加入知识星球 ↗",

      contactEmail: "商业授权邮箱",
      contactWechat: "作者微信（点击复制）",
      contactPersonalQq: "作者 QQ（点击复制）",
      contactSite: "作者官网",
      contactQq: "技术交流 QQ 群（点击复制）",
      contactPlanet: "知识星球",
      qqNote: "QQ 群 628043364 仅限技术交流；商业授权请走邮箱（2496155694@qq.com）、作者官网（https://scale-os.hongmaple.top/）或联系作者微信（mapleCx330）/ QQ（2496155694）。",

      faqTitle: "常见问题",
      faq1Q: "鹊枢（Magpie Deck）会读取或修改我的 Agent API Key 或模型供应商吗？",
      faq1A: "绝对不会。鹊枢严格遵守双零干涉铁律：不读取、不修改、不托管任何 Agent 的模型供应商、API Key、Prompt 模板或网关路由。",
      faq2Q: "为什么仅凭文件 mtime 时状态必须强制设为 \"unknown\"？",
      faq2A: "文件修改时间无法证明 Agent 正在运行还是等待输入。鹊枢将可证伪遥测作为硬门禁——只有 mtime 线索的会话一律诚实标为 phase: \"unknown\"。",
      faq3Q: "加入知识星球（枫琳agent社群）是否包含商业授权？",
      faq3A: "不包含。知识星球是个人/开发者进阶学习社群；任何商业部署均须通过邮箱（2496155694@qq.com）或作者官网（https://scale-os.hongmaple.top/）另行签署商业授权协议。",

      footerNote: "跨端多 Agent 实时指挥甲板与零干涉微内核。作者：鸿枫 (hongmaple)。",
      footerPlanet: "知识星球",
      contactEmailLink: "邮箱"
    }
  };

  var state = {
    lang: "en",
    method: "npx",
    os: "win",
    delivery: "offline",
    opts: {
      npxGithub: true,
      npmGithub: true,
      npmStart: true,
      test: true,
      gates: true,
      soak: true
    }
  };

  function load(k) {
    try { return localStorage.getItem(k); } catch (e) { return null; }
  }

  function store(k, v) {
    try { localStorage.setItem(k, v); } catch (e) { /* file:// fallback */ }
  }

  function applyLang(lang) {
    state.lang = lang === "zh" ? "zh" : "en";
    document.documentElement.lang = state.lang === "zh" ? "zh-CN" : "en";
    store("magpie_deck.lang", state.lang);

    var dict = I18N[state.lang];
    var nodes = document.querySelectorAll("[data-i18n]");
    for (var i = 0; i < nodes.length; i++) {
      var key = nodes[i].getAttribute("data-i18n");
      if (Object.prototype.hasOwnProperty.call(dict, key)) {
        nodes[i].innerHTML = dict[key];
      }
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
        lines.push("npx -y github:" + REPO_SLUG);
      } else {
        lines.push("npx -y " + PKG);
      }
      return lines.join("\n");
    }

    if (state.method === "npm") {
      if (state.opts.npmGithub) {
        lines.push("npm install -g github:" + REPO_SLUG);
      } else {
        lines.push("npm install -g " + PKG);
      }
      if (state.opts.npmStart) {
        lines.push("magpie-deckd --help");
      }
      return lines.join("\n");
    }

    if (state.method === "github-offline") {
      if (state.delivery === "offline") {
        lines.push("# Download release bundle + SHA256SUMS.txt from " + REPO + "/releases");
        if (state.os === "win") {
          lines.push(".\\install.ps1 -OfflineZip .\\magpie-deck-win32-x64.zip");
        } else {
          lines.push("./install.sh --offline-zip ./magpie-deck-linux-x64.tar.gz");
        }
      } else {
        if (state.os === "win") {
          lines.push("& ([scriptblock]::Create((irm " + RAW_BASE + "/install.ps1)))");
        } else {
          lines.push("curl -fsSL " + RAW_BASE + "/install.sh | bash");
        }
      }
      return lines.join("\n");
    }

    lines.push("git clone " + REPO + ".git");
    lines.push("cd magpie-deck");
    lines.push("npm install");
    if (state.opts.test) lines.push("npm test");
    if (state.opts.gates) {
      lines.push("npm run check:honesty");
      lines.push("npm run check:compliance");
    }
    if (state.opts.soak) {
      lines.push("npm run smoke:handshake");
      lines.push("npm run soak:test");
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
