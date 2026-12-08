/**
 * @fileoverview Zero-LLM DialogueDirector for Magpie Deck multi-pet stage.
 * Reuses @magpie-deck/i18n, maps tool calls to colloquial actions/bubbles,
 * sanitizes PaperPlane cross-session summaries (never leaking code/paths/args),
 * and enforces a global 15-minute non-task social cooldown budget over 60+ scripts.
 */

import { normalizeLocale, t } from "@magpie-deck/i18n";

export const DEFAULT_SOCIAL_COOLDOWN_MS = 15 * 60 * 1000;

function sanitizeShortToken(raw, fallback = "agent") {
  if (typeof raw !== "string") return fallback;
  let cleaned = raw.trim();
  if (!cleaned) return fallback;
  // Strip any filesystem paths, URLs, code punctuation, or CLI flags
  cleaned = cleaned
    .replace(/[A-Za-z]:\\[^\s]+/g, "")
    .replace(/(?:^|\s)\/[^\s]+/g, "")
    .replace(/https?:\/\/[^\s]+/gi, "")
    .replace(/(?:^|\s)--?[a-zA-Z0-9_-]+(?:=[^\s]+)?/g, "")
    .replace(/[{}\[\]()<>;=`"'$\\|&*?]/g, " ")
    .replace(/\s+/g, " ")
    .trim();
  if (!cleaned) return fallback;
  if (cleaned.length > 24) {
    cleaned = cleaned.slice(0, 24).trim();
  }
  return cleaned || fallback;
}

function formatEndpointTag(client, hostLabel) {
  const safeClient = sanitizeShortToken(client, "agent");
  const safeHost = typeof hostLabel === "string" && hostLabel.trim()
    ? sanitizeShortToken(hostLabel, "")
    : "";
  return safeHost ? `[${safeHost} · ${safeClient}]` : safeClient;
}

/**
 * 64 distinct bilingual dual-pet encounter scripts (zero LLM, deterministic).
 */
export const SOCIAL_SCRIPTS = Object.freeze([
  // 1-10: Head-bump bounce & friendly greetings
  {
    id: "social-01",
    category: "bounce",
    animA: "bounce-bump",
    animB: "bounce-bump",
    en: { a: "Boop! Feather collision!", b: "Whoa—elastic bounce!" },
    zh: { a: "咚！羽毛撞车啦！", b: "哇呀——Q 弹弹开！" },
  },
  {
    id: "social-02",
    category: "bounce",
    animA: "wave-wing",
    animB: "nod-happy",
    en: { a: "Morning patrol check-in!", b: "Wings warmed up and ready!" },
    zh: { a: "早安巡逻打卡！", b: "翅膀热身完毕，随时待命！" },
  },
  {
    id: "social-03",
    category: "bounce",
    animA: "high-five",
    animB: "high-five",
    en: { a: "High-wing five!", b: "Crisp! Keep the streak!" },
    zh: { a: "击掌击翅！", b: "清脆！连胜继续保持！" },
  },
  {
    id: "social-04",
    category: "bounce",
    animA: "spin-cheer",
    animB: "blink",
    en: { a: "Oops, drifted into your lane!", b: "No worries, plenty of dock!" },
    zh: { a: "哎呀，滑进你的轨道啦！", b: "没事儿，舞台底边还宽敞！" },
  },
  {
    id: "social-05",
    category: "bounce",
    animA: "hop",
    animB: "hop",
    en: { a: "Synchronized hop test?", b: "1, 2, 3—boing!" },
    zh: { a: "来个同步起跳测试？", b: "一、二、三——蹦！" },
  },
  {
    id: "social-06",
    category: "bounce",
    animA: "tilt-head",
    animB: "wave-wing",
    en: { a: "Spot any bugs on that side?", b: "Just dust—swept it off!" },
    zh: { a: "你那边看到虫子了吗？", b: "只有灰尘，已经拍掉啦！" },
  },
  {
    id: "social-07",
    category: "bounce",
    animA: "sparkle",
    animB: "sparkle",
    en: { a: "Matching aura today!", b: "Cyber plumage shining!" },
    zh: { a: "今天气场好同步！", b: "赛博羽毛闪闪发光！" },
  },
  {
    id: "social-08",
    category: "bounce",
    animA: "look-around",
    animB: "nod-happy",
    en: { a: "All quiet on the bottom rail.", b: "Smooth sailing so far!" },
    zh: { a: "底边轨道一切平静。", b: "目前航行非常丝滑！" },
  },
  {
    id: "social-09",
    category: "bounce",
    animA: "bounce-bump",
    animB: "spin-cheer",
    en: { a: "Tag, you're the lead!", b: "Haha, caught me mid-glide!" },
    zh: { a: "点到你当队长啦！", b: "哈哈，滑行途中被抓包！" },
  },
  {
    id: "social-10",
    category: "bounce",
    animA: "breath",
    animB: "wave-wing",
    en: { a: "Staying out of the user's cursor.", b: "Click-through shield steady!" },
    zh: { a: "乖乖避开主人的鼠标指针。", b: "穿透护盾稳稳在线！" },
  },

  // 11-20: Virtual Token Cookie & Snack Sharing
  {
    id: "social-11",
    category: "snack",
    animA: "offer-cookie",
    animB: "happy-nom",
    en: { a: "Want a virtual token cookie?", b: "Crunchy! Zero calories!" },
    zh: { a: "来块虚拟 Token 小饼干吗？", b: "嘎嘣脆！零卡路里！" },
  },
  {
    id: "social-12",
    category: "snack",
    animA: "offer-cookie",
    animB: "sparkle",
    en: { a: "Freshly cached biscuits!", b: "90% hit rate flavor—yum!" },
    zh: { a: "刚出炉的缓存脆饼！", b: "90% 命中率风味——真香！" },
  },
  {
    id: "social-13",
    category: "snack",
    animA: "sip-tea",
    animB: "sip-tea",
    en: { a: "Quick oolong tea break?", b: "Cheers to zero regressions!" },
    zh: { a: "来口乌龙茶歇口气？", b: "敬零回归干杯！" },
  },
  {
    id: "social-14",
    category: "snack",
    animA: "offer-cookie",
    animB: "nod-happy",
    en: { a: "Saved you a dried cyber-fish!", b: "Best dock mate ever!" },
    zh: { a: "给你留了条赛博小鱼干！", b: "不愧是最棒的桌面搭子！" },
  },
  {
    id: "social-15",
    category: "snack",
    animA: "happy-nom",
    animB: "look-around",
    en: { a: "Sharing context snacks evenly.", b: "No token crumbs wasted!" },
    zh: { a: "上下文零食平分才香。", b: "一粒 Token 碎屑都不浪费！" },
  },
  {
    id: "social-16",
    category: "snack",
    animA: "sip-tea",
    animB: "stretch",
    en: { a: "Matcha latte for long builds?", b: "Yes please—keep cool!" },
    zh: { a: "长构建配一杯抹茶拿铁？", b: "必须来一杯——冷静输出！" },
  },
  {
    id: "social-17",
    category: "snack",
    animA: "offer-cookie",
    animB: "wave-wing",
    en: { a: "Mini rice cracker drop!", b: "Caught it right in mid-air!" },
    zh: { a: "空投一块迷你米饼！", b: "半空中一口接住！" },
  },
  {
    id: "social-18",
    category: "snack",
    animA: "happy-nom",
    animB: "sparkle",
    en: { a: "Sweet prompt-cache wafer!", b: "Latency dropped just from taste!" },
    zh: { a: "香甜的提示缓存威化饼！", b: "好吃到延迟都降了一截！" },
  },
  {
    id: "social-19",
    category: "snack",
    animA: "sip-tea",
    animB: "blink",
    en: { a: "Hydration check while idle!", b: "Sipping digital sparkling water!" },
    zh: { a: "趁空闲提醒大家喝口水！", b: "咕嘟咕嘟喝口赛博气泡水！" },
  },
  {
    id: "social-20",
    category: "snack",
    animA: "offer-cookie",
    animB: "hop",
    en: { a: "Half a fortune cookie for luck!", b: "Says: all tests green!" },
    zh: { a: "分你一半幸运饼干！", b: "纸条写着：全部测试飘绿！" },
  },

  // 21-30: Pip Steward Patrol & Quota Tips
  {
    id: "social-21",
    category: "quota-tip",
    animA: "pat-shoulder",
    animB: "nod-happy",
    en: { a: "Quota is {{quotaPct}}%—steady pace!", b: "Copy that, staying crisp!" },
    zh: { a: "额度还剩 {{quotaPct}}%，稳住节奏！", b: "收到，保持精准输出！" },
  },
  {
    id: "social-22",
    category: "quota-tip",
    animA: "read-scroll",
    animB: "tilt-head",
    en: { a: "Reset radar looks calm ahead.", b: "Great, smooth runway!" },
    zh: { a: "重置雷达显示前方风平浪静。", b: "太好啦，跑道畅通无阻！" },
  },
  {
    id: "social-23",
    category: "quota-tip",
    animA: "pat-shoulder",
    animB: "sparkle",
    en: { a: "Cache hits are carrying us today!", b: "Reuse power FTW!" },
    zh: { a: "今天缓存命中率太给力啦！", b: "复用就是生产力！" },
  },
  {
    id: "social-24",
    category: "quota-tip",
    animA: "wave-wing",
    animB: "breath",
    en: { a: "Steward Pip checking memory budget.", b: "Ring buffers tidy and bounded!" },
    zh: { a: "管家小鹊例行巡检内存预算。", b: "环形缓冲整整齐齐不膨胀！" },
  },
  {
    id: "social-25",
    category: "quota-tip",
    animA: "pat-shoulder",
    animB: "wave-wing",
    en: { a: "Honesty invariant: 0 violations!", b: "Never guess from mtime alone!" },
    zh: { a: "诚实性门禁：0 违例通过！", b: "绝不靠文件时间瞎猜状态！" },
  },
  {
    id: "social-26",
    category: "quota-tip",
    animA: "look-around",
    animB: "nod-happy",
    en: { a: "Double-zero fence holds firm!", b: "Never touching model configs!" },
    zh: { a: "双零干涉红线稳稳守住！", b: "绝不乱动任何模型配置！" },
  },
  {
    id: "social-27",
    category: "quota-tip",
    animA: "pat-shoulder",
    animB: "stretch",
    en: { a: "Pacing tokens with {{quotaPct}}% left.", b: "Concise replies save wings!" },
    zh: { a: "余量 {{quotaPct}}%，精打细算跑长途。", b: "简洁回答最省翅膀力气！" },
  },
  {
    id: "social-28",
    category: "quota-tip",
    animA: "sparkle",
    animB: "read-scroll",
    en: { a: "Receipts are looking neat tonight!", b: "Ready for handover summary!" },
    zh: { a: "今晚小票账本清清爽爽！", b: "随时可以打印交接摘要！" },
  },
  {
    id: "social-29",
    category: "quota-tip",
    animA: "pat-shoulder",
    animB: "hop",
    en: { a: "Keep approvals crisp and safe!", b: "Fence tokens locked and loaded!" },
    zh: { a: "审批安全又利落！", b: "栅栏令牌单调递增零重放！" },
  },
  {
    id: "social-30",
    category: "quota-tip",
    animA: "wave-wing",
    animB: "sparkle",
    en: { a: "Zero-FPS idle standby ready.", b: "Zero wasted battery when calm!" },
    zh: { a: "静止零帧待机就位。", b: "安静时零耗电超省心！" },
  },

  // 31-40: Paper-Plane Practice & Relay
  {
    id: "social-31",
    category: "paper-plane",
    animA: "fold-paper-plane",
    animB: "catch-plane",
    en: { a: "Practicing crisp origami folds!", b: "Bullseye Bezier landing!" },
    zh: { a: "练习折个超帅的纸飞机！", b: "贝塞尔曲线精准降落！" },
  },
  {
    id: "social-32",
    category: "paper-plane",
    animA: "fold-paper-plane",
    animB: "wave-wing",
    en: { a: "Test-flying an empty glider!", b: "Loop-the-loop over the dock!" },
    zh: { a: "试飞一架空载滑翔机！", b: "在底边轨道上翻了个筋斗！" },
  },
  {
    id: "social-33",
    category: "paper-plane",
    animA: "catch-plane",
    animB: "fold-paper-plane",
    en: { a: "Toss one back over here!", b: "Inbound silent wing express!" },
    zh: { a: "往这边丢一架过来呀！", b: "静音纸翼快递起飞咯！" },
  },
  {
    id: "social-34",
    category: "paper-plane",
    animA: "read-scroll",
    animB: "nod-happy",
    en: { a: "Sanitized envelopes only!", b: "Zero paths or code leaked!" },
    zh: { a: "信封全程脱敏封装！", b: "绝不泄漏路径与源码片段！" },
  },
  {
    id: "social-35",
    category: "paper-plane",
    animA: "fold-paper-plane",
    animB: "sparkle",
    en: { a: "Creased the wingtips twice!", b: "Aerodynamic 10/10!" },
    zh: { a: "机翼折角压了双倍折痕！", b: "空气动力学满分！" },
  },
  {
    id: "social-36",
    category: "paper-plane",
    animA: "catch-plane",
    animB: "high-five",
    en: { a: "Relay handoff drill complete!", b: "Zero dropped packets!" },
    zh: { a: "接力传信演练完成！", b: "零丢包满分交接！" },
  },
  {
    id: "social-37",
    category: "paper-plane",
    animA: "tilt-head",
    animB: "fold-paper-plane",
    en: { a: "Updraft looks strong today.", b: "Perfect arc for cross-session!" },
    zh: { a: "今天上升气流不错嘛。", b: "跨会话飞递弧线刚刚好！" },
  },
  {
    id: "social-38",
    category: "paper-plane",
    animA: "wave-wing",
    animB: "catch-plane",
    en: { a: "Marking flight path clear.", b: "Touchdown with zero overlap!" },
    zh: { a: "航线净空确认完毕。", b: "丝滑着陆零遮挡！" },
  },
  {
    id: "social-39",
    category: "paper-plane",
    animA: "fold-paper-plane",
    animB: "blink",
    en: { a: "Origami relay badge earned!", b: "Wait till the next send_message!" },
    zh: { a: "解锁折纸信使小徽章！", b: "坐等下一次跨会话传话！" },
  },
  {
    id: "social-40",
    category: "paper-plane",
    animA: "sparkle",
    animB: "spin-cheer",
    en: { a: "Fleet formation aligned!", b: "Ready for multi-agent sync!" },
    zh: { a: "编队阵型对齐完毕！", b: "随时准备多机协同！" },
  },

  // 41-50: Stretch Breaks & Ergonomics
  {
    id: "social-41",
    category: "stretch",
    animA: "stretch",
    animB: "stretch",
    en: { a: "Wing stretch o'clock!", b: "Shoulder roll feels great!" },
    zh: { a: "伸个懒腰展展翅！", b: "活动肩膀好舒服呀！" },
  },
  {
    id: "social-42",
    category: "stretch",
    animA: "stretch",
    animB: "blink",
    en: { a: "Look at something 20ft away?", b: "Resting cyber-eyes for 5s!" },
    zh: { a: "远眺放松一下眼睛吧？", b: "赛博小眼闭目养神五秒！" },
  },
  {
    id: "social-43",
    category: "stretch",
    animA: "hop",
    animB: "stretch",
    en: { a: "Shake out those tail feathers!", b: "Posture check: upright!" },
    zh: { a: "抖抖尾巴松松筋骨！", b: "坐姿巡检：挺胸抬头！" },
  },
  {
    id: "social-44",
    category: "stretch",
    animA: "breath",
    animB: "breath",
    en: { a: "Deep breath in... slow exhale.", b: "Calm mind, clean commits!" },
    zh: { a: "深吸一口气……缓缓吐气。", b: "心静自然提交稳！" },
  },
  {
    id: "social-45",
    category: "stretch",
    animA: "stretch",
    animB: "wave-wing",
    en: { a: "Uncurling cramped claws!", b: "Ready for the next sprint!" },
    zh: { a: "活动活动敲键盘的小爪爪！", b: "准备迎接下一轮冲刺！" },
  },
  {
    id: "social-46",
    category: "stretch",
    animA: "spin-cheer",
    animB: "stretch",
    en: { a: "Quick 360 twirl!", b: "Balance score: 9.8!" },
    zh: { a: "原地转个 360 度圈圈！", b: "平衡感打分：9.8 分！" },
  },
  {
    id: "social-47",
    category: "stretch",
    animA: "tilt-head",
    animB: "stretch",
    en: { a: "Neck tilt left, neck tilt right.", b: "No stiff feathers allowed!" },
    zh: { a: "左歪歪头，右歪歪头。", b: "不许有任何僵硬羽毛！" },
  },
  {
    id: "social-48",
    category: "stretch",
    animA: "breath",
    animB: "nod-happy",
    en: { a: "Micro-break keeps bugs away.", b: "Fresh eyes spot edge cases!" },
    zh: { a: "小憩一下 Bug 绕道走。", b: "清醒大脑专抓边界条件！" },
  },
  {
    id: "social-49",
    category: "stretch",
    animA: "stretch",
    animB: "sparkle",
    en: { a: "Fluffing feathers to 100%!", b: "Looking extra round and cozy!" },
    zh: { a: "把羽毛蓬松度充到 100%！", b: "圆滚滚的看着超治愈！" },
  },
  {
    id: "social-50",
    category: "stretch",
    animA: "wave-wing",
    animB: "breath",
    en: { a: "Hands off keyboard for 10s?", b: "We'll watch the stage!" },
    zh: { a: "离开键盘放松十秒钟？", b: "舞台由我们来替你看着！" },
  },

  // 51-64: Cheer, Night Owls & Team Spirit
  {
    id: "social-51",
    category: "cheer",
    animA: "sparkle",
    animB: "spin-cheer",
    en: { a: "Teamwork makes the build green!", b: "Every agent doing its part!" },
    zh: { a: "齐心协力构建必绿！", b: "每个分身都在发光发热！" },
  },
  {
    id: "social-52",
    category: "cheer",
    animA: "pat-shoulder",
    animB: "sparkle",
    en: { a: "You handled that refactor cleanly!", b: "Couldn't do it without Pip!" },
    zh: { a: "刚刚那波重构干得太漂亮啦！", b: "全靠小鹊在旁边加油打气！" },
  },
  {
    id: "social-53",
    category: "night-owls",
    animA: "sip-tea",
    animB: "pat-shoulder",
    en: { a: "Late-shift companions stick together!", b: "Quiet glow, steady focus!" },
    zh: { a: "夜班小伙伴抱团取暖！", b: "柔光守护，稳稳推进！" },
  },
  {
    id: "social-54",
    category: "night-owls",
    animA: "blink",
    animB: "breath",
    en: { a: "Dimming glow so we don't dazzle.", b: "Soft luma contrast locked!" },
    zh: { a: "调柔描边亮度，不刺眼更护眼。", b: "自适应亮度对比已锁定！" },
  },
  {
    id: "social-55",
    category: "cheer",
    animA: "high-five",
    animB: "hop",
    en: { a: "Zero-leak marathon energy!", b: "Steady memory, steady heart!" },
    zh: { a: "72 小时零泄漏马拉松模式！", b: "内存稳稳的，心态也稳稳的！" },
  },
  {
    id: "social-56",
    category: "patrol",
    animA: "look-around",
    animB: "wave-wing",
    en: { a: "Checking cross-device mesh pulse.", b: "All paired nodes accounted for!" },
    zh: { a: "巡检跨端网格心跳脉冲。", b: "所有已配对节点稳稳在线！" },
  },
  {
    id: "social-57",
    category: "patrol",
    animA: "read-scroll",
    animB: "tilt-head",
    en: { a: "Checking wrist haptic vocabulary.", b: "Short-short-long ready to buzz!" },
    zh: { a: "核对手环触觉摩斯节律表。", b: "短短长三连震随时待命！" },
  },
  {
    id: "social-58",
    category: "cheer",
    animA: "spin-cheer",
    animB: "nod-happy",
    en: { a: "Clean modular architecture FTW!", b: "Zero bloat, pure speed!" },
    zh: { a: "清爽模块化架构就是爽！", b: "零冗余、纯原生极速响应！" },
  },
  {
    id: "social-59",
    category: "patrol",
    animA: "wave-wing",
    animB: "blink",
    en: { a: "OBS privacy mask standing by.", b: "Paths & bills stay secret!" },
    zh: { a: "OBS 直播脱敏护盾随时待命。", b: "路径与账单信息严密隐藏！" },
  },
  {
    id: "social-60",
    category: "cheer",
    animA: "hop",
    animB: "sparkle",
    en: { a: "Tiny wings, big command deck!", b: "Magpie Deck fleet at your service!" },
    zh: { a: "小小翅膀，大大指挥甲板！", b: "鹊枢桌宠编队随时为你效劳！" },
  },
  {
    id: "social-61",
    category: "night-owls",
    animA: "breath",
    animB: "sip-tea",
    en: { a: "Keeping watch while tasks simmer.", b: "We'll wave if an ask arrives!" },
    zh: { a: "后台任务慢炖中，我们替你守夜。", b: "一有待审批立刻举牌提醒！" },
  },
  {
    id: "social-62",
    category: "patrol",
    animA: "pat-shoulder",
    animB: "high-five",
    en: { a: "Worktrees isolated, zero conflicts!", b: "Every branch in its own lane!" },
    zh: { a: "Worktree 并发舱隔离妥当，零踩踏！", b: "每条分支各走各的专属车道！" },
  },
  {
    id: "social-63",
    category: "cheer",
    animA: "sparkle",
    animB: "wave-wing",
    en: { a: "Clean-room certified and proud!", b: "100% original plumage!" },
    zh: { a: "洁净室原创认证通过！", b: "100% 原生纯正羽毛！" },
  },
  {
    id: "social-64",
    category: "bounce",
    animA: "nod-happy",
    animB: "spin-cheer",
    en: { a: "Back to formation whenever you need!", b: "Standing by on the dock!" },
    zh: { a: "随时听候调遣归位！", b: "在底边轨道稳稳候命！" },
  },
]);

/**
 * Map a tool invocation into deterministic colloquial stage text & animation
 * without calling any LLM or exposing raw arguments/paths.
 *
 * @param {{
 *   toolName?: string,
 *   riskLevel?: string,
 *   status?: string,
 *   locale?: string,
 * }} [options]
 * @returns {{ locale: "en" | "zh", category: string, anim: string, mood: string, text: string }}
 */
export function mapToolToDialogue({
  toolName = "tool",
  riskLevel = "low",
  status = "running",
  locale = "en",
} = {}) {
  const norm = normalizeLocale(locale);
  const rawTool = String(toolName ?? "tool").trim();
  const safeTool = sanitizeShortToken(rawTool, "task");
  const lower = rawTool.toLowerCase();

  if (status === "error" || status === "failed") {
    return {
      locale: norm,
      category: "error",
      anim: "startle-bristle",
      mood: "alert",
      text:
        norm === "zh"
          ? `哇啊！${safeTool} 刚刚炸毛报错啦！`
          : `Whoa! ${safeTool} bristled with an error!`,
    };
  }

  if (status === "waiting" || riskLevel === "high" || riskLevel === "critical") {
    return {
      locale: norm,
      category: "approval",
      anim: "jump-alert",
      mood: "waiting",
      text: t(norm, "pet.toolAlert", { tool: safeTool }),
    };
  }

  if (/(?:grep|search|find|glob|read|view|list|inspect|ripgrep)/i.test(lower)) {
    return {
      locale: norm,
      category: "search",
      anim: "search-lens",
      mood: "working",
      text:
        norm === "zh"
          ? `举着放大镜翻找线索（${t(norm, "pet.toolSearching")}）`
          : t(norm, "pet.toolSearching"),
    };
  }

  if (/(?:test|cargo|vitest|jest|pytest|check|lint|build|tsc|verify)/i.test(lower)) {
    return {
      locale: norm,
      category: "test",
      anim: "type-fast",
      mood: "working",
      text:
        norm === "zh"
          ? `戴好安全帽：${t(norm, "pet.toolTesting")}`
          : `Hard hat on: ${t(norm, "pet.toolTesting")}`,
    };
  }

  if (/(?:write|edit|replace|apply_edits|patch|create|delete|format)/i.test(lower)) {
    return {
      locale: norm,
      category: "write",
      anim: "type-fast",
      mood: "working",
      text:
        norm === "zh"
          ? "正在细心打磨代码羽毛..."
          : "Polishing code feathers on the workspace...",
    };
  }

  if (/(?:git|commit|branch|worktree|checkout|diff|merge|rebase)/i.test(lower)) {
    return {
      locale: norm,
      category: "git",
      anim: "read-scroll",
      mood: "working",
      text:
        norm === "zh"
          ? "正在整理 Git 分支与检查点..."
          : "Organizing Git branches and checkpoints...",
    };
  }

  return {
    locale: norm,
    category: "general",
    anim: "type-fast",
    mood: "working",
    text:
      norm === "zh"
        ? `正在专注处理 ${safeTool}...`
        : `Working steadily on ${safeTool}...`,
  };
}

/**
 * Format a strictly sanitized cross-session PaperPlane dialogue summary.
 * Never echoes raw message text, code blocks, file paths, or command arguments.
 *
 * @param {{
 *   fromClient?: string,
 *   fromHostLabel?: string,
 *   toClient?: string,
 *   toHostLabel?: string,
 *   kind?: string,
 *   locale?: string,
 * }} [options]
 */
export function formatPaperPlaneDialogue({
  fromClient = "agent",
  fromHostLabel = "",
  toClient = "agent",
  toHostLabel = "",
  kind = "handoff",
  locale = "en",
} = {}) {
  const norm = normalizeLocale(locale);
  const fromTag = formatEndpointTag(fromClient, fromHostLabel);
  const toTag = formatEndpointTag(toClient, toHostLabel);
  const safeKind = sanitizeShortToken(kind, "handoff");

  if (norm === "zh") {
    const senderText = `折好纸飞机飞向 ${toTag}！`;
    const receiverText = `收到来自 ${fromTag} 的协作信号！`;
    const summary = t("zh", "pet.paperPlaneDelivered", { from: fromTag, to: toTag });
    return {
      locale: norm,
      kind: safeKind,
      fromTag,
      toTag,
      senderText,
      receiverText,
      summary,
    };
  }

  const senderText = `Folding a paper plane to ${toTag}!`;
  const receiverText = `Caught a collaboration note from ${fromTag}!`;
  const summary = t("en", "pet.paperPlaneDelivered", { from: fromTag, to: toTag });
  return {
    locale: norm,
    kind: safeKind,
    fromTag,
    toTag,
    senderText,
    receiverText,
    summary,
  };
}

/**
 * Deterministic zero-LLM DialogueDirector enforcing a global 15-minute cooldown
 * budget for non-task dual-pet social encounters.
 */
export class DialogueDirector {
  #locale;
  #cooldownMs;
  #lastSocialAt;
  #cursor = 0;

  /**
   * @param {{
   *   locale?: string,
   *   socialCooldownMs?: number,
   *   initialLastSocialAt?: number | null,
   * }} [options]
   */
  constructor({
    locale = "en",
    socialCooldownMs = DEFAULT_SOCIAL_COOLDOWN_MS,
    initialLastSocialAt = null,
  } = {}) {
    this.#locale = normalizeLocale(locale);
    this.#cooldownMs =
      typeof socialCooldownMs === "number" && Number.isFinite(socialCooldownMs) && socialCooldownMs >= 0
        ? socialCooldownMs
        : DEFAULT_SOCIAL_COOLDOWN_MS;
    this.#lastSocialAt =
      typeof initialLastSocialAt === "number" && Number.isFinite(initialLastSocialAt)
        ? initialLastSocialAt
        : null;
  }

  get locale() {
    return this.#locale;
  }

  setLocale(locale) {
    this.#locale = normalizeLocale(locale);
    return this.#locale;
  }

  get cooldownMs() {
    return this.#cooldownMs;
  }

  get lastSocialAt() {
    return this.#lastSocialAt;
  }

  /**
   * Check whether a non-task social encounter may trigger at timestamp `now`.
   * @param {number} [now=Date.now()]
   */
  canTriggerSocial(now = Date.now()) {
    if (this.#lastSocialAt === null) return true;
    return now - this.#lastSocialAt >= this.#cooldownMs;
  }

  /**
   * Remaining cooldown milliseconds before next allowed social encounter.
   * @param {number} [now=Date.now()]
   */
  getSocialBudgetRemainingMs(now = Date.now()) {
    if (this.#lastSocialAt === null) return 0;
    return Math.max(0, this.#cooldownMs - (now - this.#lastSocialAt));
  }

  /**
   * Attempt to trigger a dual-pet non-task social encounter within the global cooldown budget.
   * Returns `null` when cooldown has not elapsed.
   *
   * @param {object} petA
   * @param {object} petB
   * @param {number} [now=Date.now()]
   * @param {{ quotaPct?: number }} [context]
   */
  tryTriggerSocialEncounter(petA, petB, now = Date.now(), context = {}) {
    if (!petA || !petB || petA.id === petB.id) return null;
    if (!this.canTriggerSocial(now)) return null;

    const script = SOCIAL_SCRIPTS[this.#cursor % SOCIAL_SCRIPTS.length];
    this.#cursor = (this.#cursor + 1) % SOCIAL_SCRIPTS.length;
    this.#lastSocialAt = now;

    const quotaPct =
      typeof context?.quotaPct === "number" && Number.isFinite(context.quotaPct)
        ? Math.max(0, Math.min(100, Math.round(context.quotaPct)))
        : 62;

    const templateSet = script[this.#locale] ?? script.en;
    const lineA = templateSet.a.replace(/\{\{\s*quotaPct\s*\}\}/g, String(quotaPct));
    const lineB = templateSet.b.replace(/\{\{\s*quotaPct\s*\}\}/g, String(quotaPct));

    return {
      scriptId: script.id,
      category: script.category,
      locale: this.#locale,
      petAId: petA.id,
      petBId: petB.id,
      animA: script.animA,
      animB: script.animB,
      lineA,
      lineB,
      triggeredAt: now,
      nextAllowedAt: now + this.#cooldownMs,
    };
  }

  /**
   * Task-event tool dialogue (never consumes or blocks on social cooldown).
   */
  mapToolToDialogue(options = {}) {
    return mapToolToDialogue({
      ...options,
      locale: options.locale ?? this.#locale,
    });
  }

  /**
   * Task-event PaperPlane dialogue (never consumes or blocks on social cooldown).
   */
  formatPaperPlaneDialogue(options = {}) {
    return formatPaperPlaneDialogue({
      ...options,
      locale: options.locale ?? this.#locale,
    });
  }
}
