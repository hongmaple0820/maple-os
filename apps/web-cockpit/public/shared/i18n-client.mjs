/**
 * @fileoverview Zero-dependency browser/Node i18n dictionary (en / zh) and theme helper.
 */

export const CLIENT_LOCALES = Object.freeze(["en", "zh"]);
export const CLIENT_THEMES = Object.freeze(["auto", "dark", "light"]);

export const CLIENT_DICTIONARIES = Object.freeze({
  en: Object.freeze({
    appName: "Magpie Deck",
    subtitle: "Multi-Agent Command Cockpit",
    connected: "Connected",
    disconnected: "Reconnecting...",
    author: "鸿枫 / hongmaple",
    licenseNotice: "Magpie Deck Community License v1.0",
    tabs: Object.freeze({
      overview: "Cockpit",
      receipt: "3D Handover Receipt",
      stage: "Live Stage",
      plugins: "Plugin Sandbox",
    }),
    controls: Object.freeze({
      hudMode: "HUD Mode",
      locale: "Language",
      theme: "Theme",
      privacyMode: "Privacy Mode",
      focusShield: "Focus Shield",
      openStage: "Open Transparent Stage",
      openObs: "Open OBS Broadcast",
      refresh: "Refresh",
      patPip: "Pat Pip",
      socialBtn: "Trigger Pet Chat",
    }),
    hudModes: Object.freeze({
      bar: "Bar",
      notch: "Notch",
      orb: "Orb",
      dock: "Dock",
    }),
    themes: Object.freeze({
      auto: "Auto",
      dark: "Dark",
      light: "Light",
    }),
    phases: Object.freeze({
      running: "Running",
      waiting: "Needs You",
      idle: "Idle",
      ended: "Ended",
      unknown: "Unknown",
    }),
    approvals: Object.freeze({
      title: "Pending Approvals",
      none: "No pending approvals — all wings clear.",
      allowOnce: "Allow Once",
      alwaysAllow: "Always Allow",
      deny: "Deny",
      slotPrefix: "Alt+",
    }),
    sessions: Object.freeze({
      title: "Agent Sessions",
      empty: "No active sessions reported yet.",
      sourcePrefix: "Source:",
    }),
    quotas: Object.freeze({
      title: "Quotas & Usage",
      noQuotas: "No quota feeds attached.",
      tokens24h: "24h Tokens",
      cost24h: "Est. Cost",
      remaining: "remaining",
    }),
    stage: Object.freeze({
      title: "Multi-Pet Collaborative Stage",
      obsTitle: "OBS Transparent Broadcast Theater (Privacy Forced)",
      idlePaused: "0 fps idle",
      activeAnimating: "Live RAF",
      focusQuiet: "Focus Shield Quiet",
      privacyForced: "Privacy Mask Forced",
      paperPlaneTitle: "PaperPlane Handoff",
    }),
    receipt: Object.freeze({
      title: "3D Thermal Handover Receipt 2.0",
      badge: "Drag & Flick Physics",
      slotLabel: "AWAY HANDOVER · DRAG & FLICK",
      thermal: "Thermal Paper",
      cyber: "Cyber Dark",
      reprint: "Reprint",
      copyPng: "Copy 2x PNG",
      savePng: "Save PNG",
      print: "Print",
      sessionsSec: "SESSIONS HANDOVER",
      approvalsSec: "APPROVALS LEDGER",
      usageSec: "TOKENS & CACHE",
      reviewSec: "NEEDS REVIEW",
      totalSessions: "Total / Active",
      waitingSessions: "Waiting / Unknown",
      pendingResolved: "Pending / Resolved",
      highRisk: "High-Risk Pending",
      tokensInOut: "Input / Output",
      cacheHit: "Cache Hit Rate",
      lowestQuota: "Lowest Quota",
      noReview: "All sessions verified cleanly",
      copied: "Copied 2x PNG receipt to clipboard!",
      saved: "Saved 2x PNG receipt.",
      reprinted: "Handover receipt reprinted.",
      footer: "DRAG · FLICK · COPY · PRINT",
    }),
    sandbox: Object.freeze({
      title: "Sandboxed Plugin UI Slot",
      subtitle: "Isolated iframe (sandbox=\"allow-scripts\", connect-src 'none', <= 64KB, userActivation enforced)",
      pushSnapshot: "Push Snapshot to Plugin",
      lastAction: "Last Validated Action",
      rejected: "Rejected",
      noneYet: "Waiting for user-activated action...",
    }),
  }),
  zh: Object.freeze({
    appName: "鹊枢 Magpie Deck",
    subtitle: "跨端多 Agent 指挥驾驶舱",
    connected: "已连接守护进程",
    disconnected: "重连中...",
    author: "鸿枫 / hongmaple",
    licenseNotice: "Magpie Deck 社区许可协议 v1.0",
    tabs: Object.freeze({
      overview: "主驾驶舱",
      receipt: "3D 交接小票",
      stage: "实时桌宠舞台",
      plugins: "插件沙箱槽",
    }),
    controls: Object.freeze({
      hudMode: "HUD 形态",
      locale: "语言",
      theme: "主题",
      privacyMode: "隐私脱敏",
      focusShield: "心流护盾",
      openStage: "打开透明舞台",
      openObs: "打开 OBS 剧场",
      refresh: "刷新",
      patPip: "摸摸小鹊",
      socialBtn: "触发双宠互动",
    }),
    hudModes: Object.freeze({
      bar: "灵动药丸",
      notch: "刘海双翼",
      orb: "双环星体",
      dock: "侧边竖条",
    }),
    themes: Object.freeze({
      auto: "跟随系统",
      dark: "深色",
      light: "浅色",
    }),
    phases: Object.freeze({
      running: "运行中",
      waiting: "等你拍板",
      idle: "空闲",
      ended: "已结束",
      unknown: "未知",
    }),
    approvals: Object.freeze({
      title: "待审批队列",
      none: "暂无待审批指令，航道畅通。",
      allowOnce: "批准一次",
      alwaysAllow: "始终允许",
      deny: "拒绝",
      slotPrefix: "Alt+",
    }),
    sessions: Object.freeze({
      title: "Agent 会话实况",
      empty: "暂未发现活跃会话。",
      sourcePrefix: "信源:",
    }),
    quotas: Object.freeze({
      title: "额度与算力账本",
      noQuotas: "暂未接入额度源。",
      tokens24h: "24h Tokens",
      cost24h: "估算费用",
      remaining: "剩余",
    }),
    stage: Object.freeze({
      title: "多桌宠协作舞台",
      obsTitle: "OBS 透明直播剧场（强制脱敏）",
      idlePaused: "0 fps 静止休眠",
      activeAnimating: "动画渲染中",
      focusQuiet: "心流护盾静默",
      privacyForced: "已强制隐私脱敏",
      paperPlaneTitle: "纸飞机递信中",
    }),
    receipt: Object.freeze({
      title: "3D 热敏交接小票 2.0",
      badge: "真实物理可甩动",
      slotLabel: "离席交接 · 拖拽甩动",
      thermal: "热敏纸",
      cyber: "赛博黑",
      reprint: "重新出纸",
      copyPng: "复制 2x PNG",
      savePng: "保存 PNG",
      print: "打印小票",
      sessionsSec: "会话交接汇总",
      approvalsSec: "审批处理台账",
      usageSec: "算力与缓存命中",
      reviewSec: "需人工复核项",
      totalSessions: "总计 / 活跃",
      waitingSessions: "等待 / 未知",
      pendingResolved: "待处理 / 已处理",
      highRisk: "高危待审批",
      tokensInOut: "输入 / 输出",
      cacheHit: "缓存命中率",
      lowestQuota: "最低剩余额度",
      noReview: "全部会话状态均已核验",
      copied: "已复制 2x 高清小票到剪贴板！",
      saved: "已保存 2x 高清 PNG 小票。",
      reprinted: "已重新打印交接小票。",
      footer: "拖拽 · 甩动 · 复制 · 打印",
    }),
    sandbox: Object.freeze({
      title: "第三方插件沙箱 UI 槽",
      subtitle: "隔离 iframe（sandbox=\"allow-scripts\"，connect-src 'none'，<= 64KB，强制 userActivation）",
      pushSnapshot: "推送快照至插件",
      lastAction: "最近一次合规指令",
      rejected: "已拦截",
      noneYet: "等待用户显式点击触发...",
    }),
  }),
});

export function normalizeClientLocale(locale) {
  if (typeof locale !== "string") return "en";
  const cleaned = locale.trim().toLowerCase();
  if (cleaned === "zh" || cleaned.startsWith("zh-") || cleaned.startsWith("zh_")) {
    return "zh";
  }
  return "en";
}

function lookupPath(obj, dottedKey) {
  let cur = obj;
  for (const part of String(dottedKey).split(".")) {
    if (!cur || typeof cur !== "object" || !(part in cur)) return undefined;
    cur = cur[part];
  }
  return typeof cur === "string" ? cur : undefined;
}

export function tClient(locale, key, vars) {
  const norm = normalizeClientLocale(locale);
  const template =
    lookupPath(CLIENT_DICTIONARIES[norm], key) ??
    lookupPath(CLIENT_DICTIONARIES.en, key) ??
    key;
  if (!vars || typeof vars !== "object") return template;
  return template.replace(/\{\{\s*([a-zA-Z0-9_.-]+)\s*\}\}/g, (match, name) => {
    return Object.prototype.hasOwnProperty.call(vars, name) && vars[name] !== undefined
      ? String(vars[name])
      : match;
  });
}

export function resolveTheme(themeSetting = "auto", matchMediaFn) {
  if (themeSetting === "dark" || themeSetting === "light") {
    return themeSetting;
  }
  const mm =
    typeof matchMediaFn === "function"
      ? matchMediaFn
      : typeof globalThis.window?.matchMedia === "function"
        ? globalThis.window.matchMedia.bind(globalThis.window)
        : null;
  if (mm) {
    try {
      return mm("(prefers-color-scheme: light)")?.matches ? "light" : "dark";
    } catch {
      return "dark";
    }
  }
  return "dark";
}

export function applyThemeToDocument(themeSetting = "auto", doc = globalThis.document) {
  const resolved = resolveTheme(themeSetting);
  if (doc?.documentElement) {
    doc.documentElement.dataset.theme = resolved;
    doc.documentElement.dataset.themeSetting = themeSetting;
  }
  return resolved;
}
