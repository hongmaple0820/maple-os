import React from "react";

interface PetSvgProps {
  skin: string;
  mood: string;
  size?: number;
  accentHex?: string;
  companionTag?: string;
  client?: string;
  emote?: string | null;
  facing?: number;
  accessories?: string[];
}

export const WARDROBE_ACCESSORY_OPTIONS = [
  { id: "hat-crown", zh: "星辰皇冠", en: "Star Crown" },
  { id: "glasses-cyber", zh: "赛博护目镜", en: "Cyber Shades" },
  { id: "scarf-maple", zh: "红枫围巾", en: "Maple Scarf" },
  { id: "halo-star", zh: "光环星冕", en: "Star Halo" },
  { id: "bowtie-gold", zh: "金羽领结", en: "Gold Bowtie" },
  { id: "headphones", zh: "降噪耳机", en: "Studio Phones" },
] as const;

type RoleKind =
  | "pip"
  | "claude"
  | "codex"
  | "dsh"
  | "antigravity"
  | "opencode"
  | "gemini"
  | "qwen"
  | "cursor"
  | "cline"
  | "custom";

interface RoleVisualTheme {
  role: RoleKind;
  bodyTop: string;
  bodyMid: string;
  bodyBot: string;
  wingFill: string;
  bellyTop: string;
  bellyBot: string;
  accent: string;
  secondaryAccent: string;
}

function resolveRoleKind(client?: string, companionTag?: string): RoleKind {
  const key = `${client ?? ""} ${companionTag ?? ""}`.trim().toLowerCase();
  if (!key || key === "pip" || key.includes("pip")) return "pip";
  if (key.includes("claude")) return "claude";
  if (key.includes("codex") || key.includes("openai")) return "codex";
  if (key.includes("dsh") || key.includes("deepseek")) return "dsh";
  if (key.includes("antigravity") || key.includes("agy")) return "antigravity";
  if (key.includes("opencode")) return "opencode";
  if (key.includes("gemini")) return "gemini";
  if (key.includes("qwen")) return "qwen";
  if (key.includes("cursor")) return "cursor";
  if (key.includes("cline")) return "cline";
  return "custom";
}

function getRoleTheme(role: RoleKind, accentHex: string): RoleVisualTheme {
  switch (role) {
    case "pip":
      return {
        role,
        bodyTop: "#134e4a",
        bodyMid: "#064e3b",
        bodyBot: "#022c22",
        wingFill: "#0f3f38",
        bellyTop: "#ecfdf5",
        bellyBot: "#a7f3d0",
        accent: "#34d399",
        secondaryAccent: "#fbbf24",
      };
    case "claude":
      return {
        role,
        bodyTop: "#7c2d12",
        bodyMid: "#451a03",
        bodyBot: "#271002",
        wingFill: "#64260e",
        bellyTop: "#fffbeb",
        bellyBot: "#fde68a",
        accent: "#f59e0b",
        secondaryAccent: "#fb923c",
      };
    case "codex":
      return {
        role,
        bodyTop: "#1e40af",
        bodyMid: "#1e3a8a",
        bodyBot: "#0f172a",
        wingFill: "#172554",
        bellyTop: "#eff6ff",
        bellyBot: "#bfdbfe",
        accent: "#3b82f6",
        secondaryAccent: "#38bdf8",
      };
    case "dsh":
      return {
        role,
        bodyTop: "#115e59",
        bodyMid: "#134e4a",
        bodyBot: "#042f2e",
        wingFill: "#0d3b37",
        bellyTop: "#f0fdfa",
        bellyBot: "#99f6e4",
        accent: "#10b981",
        secondaryAccent: "#2dd4bf",
      };
    case "antigravity":
      return {
        role,
        bodyTop: "#5b21b6",
        bodyMid: "#3b0764",
        bodyBot: "#1e1b4b",
        wingFill: "#4c1d95",
        bellyTop: "#f5f3ff",
        bellyBot: "#ddd6fe",
        accent: "#a78bfa",
        secondaryAccent: "#e879f9",
      };
    case "opencode":
      return {
        role,
        bodyTop: "#0e7490",
        bodyMid: "#164e63",
        bodyBot: "#083344",
        wingFill: "#155e75",
        bellyTop: "#ecfeff",
        bellyBot: "#a5f3fc",
        accent: "#14b8a6",
        secondaryAccent: "#22d3ee",
      };
    case "gemini":
      return {
        role,
        bodyTop: "#1d4ed8",
        bodyMid: "#312e81",
        bodyBot: "#172554",
        wingFill: "#1e3a8a",
        bellyTop: "#eef2ff",
        bellyBot: "#c7d2fe",
        accent: "#60a5fa",
        secondaryAccent: "#c084fc",
      };
    case "qwen":
      return {
        role,
        bodyTop: "#4338ca",
        bodyMid: "#312e81",
        bodyBot: "#1e1b4b",
        wingFill: "#3730a3",
        bellyTop: "#eef2ff",
        bellyBot: "#c7d2fe",
        accent: "#818cf8",
        secondaryAccent: "#a78bfa",
      };
    case "cursor":
      return {
        role,
        bodyTop: "#475569",
        bodyMid: "#1e293b",
        bodyBot: "#0f172a",
        wingFill: "#334155",
        bellyTop: "#f8fafc",
        bellyBot: "#cbd5e1",
        accent: "#cbd5e1",
        secondaryAccent: "#38bdf8",
      };
    case "cline":
      return {
        role,
        bodyTop: "#9a3412",
        bodyMid: "#7c2d12",
        bodyBot: "#431407",
        wingFill: "#7c2d12",
        bellyTop: "#fff7ed",
        bellyBot: "#fed7aa",
        accent: "#fb923c",
        secondaryAccent: "#fbbf24",
      };
    default:
      return {
        role,
        bodyTop: "#334155",
        bodyMid: "#1e293b",
        bodyBot: "#0f172a",
        wingFill: "#1e293b",
        bellyTop: "#f8fafc",
        bellyBot: "#cbd5e1",
        accent: accentHex || "#38bdf8",
        secondaryAccent: "#f472b6",
      };
  }
}

function Eyes({
  mood,
  lx,
  rx,
  y,
  iris,
  happyColor,
}: {
  mood: string;
  lx: number;
  rx: number;
  y: number;
  iris: string;
  happyColor: string;
}) {
  if (mood === "happy") {
    return (
      <>
        <path
          d={`M${lx - 5} ${y + 2} Q${lx} ${y - 5} ${lx + 5} ${y + 2}`}
          fill="none"
          stroke={happyColor}
          strokeWidth={2.6}
          strokeLinecap="round"
        />
        <path
          d={`M${rx - 5} ${y + 2} Q${rx} ${y - 5} ${rx + 5} ${y + 2}`}
          fill="none"
          stroke={happyColor}
          strokeWidth={2.6}
          strokeLinecap="round"
        />
      </>
    );
  }
  if (mood === "sleep") {
    return (
      <>
        <path
          d={`M${lx - 5} ${y + 1} Q${lx} ${y + 4} ${lx + 5} ${y + 1}`}
          fill="none"
          stroke="#94a3b8"
          strokeWidth={2.2}
          strokeLinecap="round"
        />
        <path
          d={`M${rx - 5} ${y + 1} Q${rx} ${y + 4} ${rx + 5} ${y + 1}`}
          fill="none"
          stroke="#94a3b8"
          strokeWidth={2.2}
          strokeLinecap="round"
        />
      </>
    );
  }
  const color = mood === "waiting" ? "#fbbf24" : iris;
  return (
    <g>
      <circle cx={lx} cy={y} r={6.8} fill="#0b1020" />
      <circle cx={lx} cy={y} r={5.4} fill={color} />
      <circle cx={lx - 2} cy={y - 2} r={2} fill="#ffffff" />
      <circle cx={rx} cy={y} r={6.8} fill="#0b1020" />
      <circle cx={rx} cy={y} r={5.4} fill={color} />
      <circle cx={rx - 2} cy={y - 2} r={2} fill="#ffffff" />
    </g>
  );
}

const RoleAccessories: React.FC<{ theme: RoleVisualTheme; mood: string }> = ({ theme, mood }) => {
  const glow = mood === "waiting" ? "#fbbf24" : theme.accent;
  switch (theme.role) {
    case "pip":
      // Emerald crown crest & bowtie
      return (
        <g className="pet-role-accessory" data-role="pip">
          <path
            d="M52 33 L56 17 L64 27 L72 17 L76 33 Z"
            fill={glow}
            stroke="#064e3b"
            strokeWidth={1.3}
            strokeLinejoin="round"
          />
          <circle cx={56} cy={16} r={2.3} fill="#fef08a" />
          <circle cx={72} cy={16} r={2.3} fill="#fef08a" />
          {/* Emerald bowtie */}
          <path
            d="M53 74 L63 79 L53 84 Z M75 74 L65 79 L75 84 Z"
            fill={theme.accent}
            stroke="#064e3b"
            strokeWidth={1.1}
            strokeLinejoin="round"
          />
          <circle cx={64} cy={79} r={3} fill="#fbbf24" />
        </g>
      );
    case "claude":
      // Amber architect glasses & sweeping side plume
      return (
        <g className="pet-role-accessory" data-role="claude">
          <path
            d="M72 30 Q90 12 96 27 Q85 33 74 34 Z"
            fill={theme.accent}
            stroke="#78350f"
            strokeWidth={1.2}
          />
          <circle cx={50} cy={57} r={9.2} fill="rgba(251,191,36,0.14)" stroke="#fbbf24" strokeWidth={2} />
          <circle cx={78} cy={57} r={9.2} fill="rgba(251,191,36,0.14)" stroke="#fbbf24" strokeWidth={2} />
          <line x1={59.2} y1={57} x2={68.8} y2={57} stroke="#fbbf24" strokeWidth={2} />
          <path d="M56 77 L64 85 L72 77" fill="none" stroke={theme.accent} strokeWidth={2} strokeLinecap="round" />
        </g>
      );
    case "codex":
      // Cobalt cyber visor & chevron badge
      return (
        <g className="pet-role-accessory" data-role="codex">
          <rect
            x={39}
            y={49}
            width={50}
            height={16}
            rx={6}
            fill="rgba(56,189,248,0.22)"
            stroke="#60a5fa"
            strokeWidth={2}
          />
          <line x1={43} y1={53} x2={57} y2={53} stroke="#bae6fd" strokeWidth={1.4} strokeLinecap="round" opacity={0.75} />
          <path
            d="M54 78 L64 85 L74 78 M54 84 L64 91 L74 84"
            fill="none"
            stroke={theme.secondaryAccent}
            strokeWidth={2.2}
            strokeLinecap="round"
            strokeLinejoin="round"
          />
        </g>
      );
    case "dsh":
      // Jade hood silhouette & scanner lens monocle
      return (
        <g className="pet-role-accessory" data-role="dsh">
          <path
            d="M30 62 C26 34 45 20 64 18 C83 20 102 34 98 62 C88 43 78 39 64 39 C50 39 40 43 30 62 Z"
            fill="rgba(16,185,129,0.32)"
            stroke={theme.secondaryAccent}
            strokeWidth={1.6}
          />
          <circle cx={78} cy={57} r={9.5} fill="rgba(45,212,191,0.18)" stroke="#2dd4bf" strokeWidth={2} />
          <circle cx={78} cy={57} r={3} fill="#5eead4" opacity={0.85} />
          <line x1={87} y1={57} x2={96} y2={55} stroke="#2dd4bf" strokeWidth={1.8} />
        </g>
      );
    case "antigravity":
      // Violet orbital halo & 4-point star
      return (
        <g className="pet-role-accessory" data-role="antigravity">
          <ellipse
            cx={64}
            cy={24}
            rx={34}
            ry={8.5}
            fill="none"
            stroke={theme.secondaryAccent}
            strokeWidth={2.2}
            transform="rotate(-9 64 24)"
          />
          <path
            d="M64 74 L67 80 L73 83 L67 86 L64 92 L61 86 L55 83 L61 80 Z"
            fill={glow}
            stroke="#f5f3ff"
            strokeWidth={0.9}
          />
          <circle cx={96} cy={22} r={2.6} fill="#e879f9" />
        </g>
      );
    case "opencode":
      // Teal scarf & bracket badge
      return (
        <g className="pet-role-accessory" data-role="opencode">
          <path
            d="M39 71 Q64 79 89 71 L86 79 Q64 87 42 79 Z"
            fill={theme.accent}
            stroke="#083344"
            strokeWidth={1.1}
          />
          <path d="M77 75 L92 89 L84 93 L71 80 Z" fill={theme.secondaryAccent} />
          <text
            x={64}
            y={93}
            textAnchor="middle"
            fontSize={10.5}
            fontWeight={700}
            fontFamily="monospace"
            fill="#0e7490"
          >
            {"{ }"}
          </text>
        </g>
      );
    case "gemini":
      // Twin-star badge & luminous crest
      return (
        <g className="pet-role-accessory" data-role="gemini">
          <path
            d="M55 24 L57.5 30 L63 32 L57.5 34 L55 40 L52.5 34 L47 32 L52.5 30 Z"
            fill="#93c5fd"
          />
          <path
            d="M73 21 L75 26 L80 27.5 L75 29 L73 34 L71 29 L66 27.5 L71 26 Z"
            fill="#c084fc"
          />
          <path
            d="M56 79 L60 85 L56 91 L52 85 Z M72 79 L76 85 L72 91 L68 85 Z"
            fill={theme.accent}
          />
        </g>
      );
    default:
      return (
        <g className="pet-role-accessory" data-role="custom">
          <path
            d="M44 73 Q64 79 84 73 L80 80 Q64 85 48 80 Z"
            fill={theme.accent}
            opacity={0.92}
          />
        </g>
      );
  }
};

const WardrobeAccessories: React.FC<{ items: string[]; accent: string }> = ({
  items,
  accent,
}) => {
  if (!items.length) return null;
  return (
    <g className="pet-wardrobe-layer">
      {items.includes("halo-star") && (
        <ellipse
          cx={64}
          cy={14}
          rx={22}
          ry={5}
          fill="none"
          stroke="#fde047"
          strokeWidth={2.4}
          opacity={0.92}
        />
      )}
      {items.includes("hat-crown") && (
        <g>
          <path
            d="M46 31 L50 13 L64 23 L78 13 L82 31 Z"
            fill="#fbbf24"
            stroke="#92400e"
            strokeWidth={1.4}
            strokeLinejoin="round"
          />
          <circle cx={64} cy={22} r={2.6} fill="#f43f5e" />
        </g>
      )}
      {items.includes("headphones") && (
        <g>
          <path
            d="M31 56 C31 24 97 24 97 56"
            fill="none"
            stroke="#e2e8f0"
            strokeWidth={3.2}
            strokeLinecap="round"
          />
          <rect x={24} y={48} width={10} height={19} rx={5} fill="#0f172a" stroke={accent} strokeWidth={1.6} />
          <rect x={94} y={48} width={10} height={19} rx={5} fill="#0f172a" stroke={accent} strokeWidth={1.6} />
        </g>
      )}
      {items.includes("glasses-cyber") && (
        <g>
          <rect x={39} y={50} width={22} height={12} rx={4} fill="rgba(15,23,42,0.72)" stroke="#22d3ee" strokeWidth={1.8} />
          <rect x={67} y={50} width={22} height={12} rx={4} fill="rgba(15,23,42,0.72)" stroke="#22d3ee" strokeWidth={1.8} />
          <line x1={61} y1={56} x2={67} y2={56} stroke="#22d3ee" strokeWidth={1.8} />
        </g>
      )}
      {items.includes("scarf-maple") && (
        <g>
          <path
            d="M38 73 Q64 84 90 73 L86 84 Q64 93 42 84 Z"
            fill="#ef4444"
            stroke="#991b1b"
            strokeWidth={1.2}
          />
          <path d="M74 80 L84 98 L73 99 L67 84 Z" fill="#dc2626" />
        </g>
      )}
      {items.includes("bowtie-gold") && (
        <g>
          <path d="M51 74 L63 80 L51 86 Z M77 74 L65 80 L77 86 Z" fill="#fbbf24" stroke="#92400e" strokeWidth={1.1} />
          <circle cx={64} cy={80} r={3.2} fill="#fef08a" />
        </g>
      )}
    </g>
  );
};

const EmoteOverlay: React.FC<{ emote?: string | null }> = ({ emote }) => {
  const key = (emote ?? "").trim().toLowerCase();
  if (!key) return null;
  if (key === "heart") {
    return (
      <g className="pet-emote-float">
        <path
          d="M99 24 C99 19 106 19 106 24 C106 29 99 34 99 34 C99 34 92 29 92 24 C92 19 99 19 99 24 Z"
          fill="#fb7185"
        />
        <path
          d="M111 14 C111 11 115 11 115 14 C115 17 111 20 111 20 C111 20 107 17 107 14 C107 11 111 11 111 14 Z"
          fill="#f472b6"
        />
      </g>
    );
  }
  if (key === "snack") {
    return (
      <g className="pet-emote-float">
        <circle cx={102} cy={22} r={9} fill="#f59e0b" stroke="#78350f" strokeWidth={1.5} />
        <circle cx={99} cy={19} r={2} fill="#fef08a" />
        <circle cx={105} cy={24} r={1.8} fill="#78350f" />
      </g>
    );
  }
  if (key === "zzz" || key === "sleep") {
    return (
      <g className="pet-emote-float">
        <text x={92} y={28} fill="#94a3b8" fontSize={12} fontWeight={700}>Z</text>
        <text x={102} y={18} fill="#cbd5e1" fontSize={14} fontWeight={700}>z</text>
        <text x={112} y={10} fill="#e2e8f0" fontSize={10} fontWeight={700}>z</text>
      </g>
    );
  }
  if (key === "party") {
    return (
      <g className="pet-emote-float">
        <circle cx={96} cy={18} r={3.5} fill="#fbbf24" />
        <circle cx={108} cy={24} r={3} fill="#34d399" />
        <circle cx={103} cy={12} r={2.8} fill="#f472b6" />
        <circle cx={24} cy={22} r={3} fill="#38bdf8" />
      </g>
    );
  }
  if (key === "music") {
    return (
      <g className="pet-emote-float">
        <text x={96} y={24} fill="#38bdf8" fontSize={16} fontWeight={700}>♪</text>
        <text x={108} y={15} fill="#c084fc" fontSize={13} fontWeight={700}>♫</text>
      </g>
    );
  }
  if (key === "whee") {
    return (
      <g className="pet-emote-float">
        <path d="M14 42 Q24 38 30 44" fill="none" stroke="#38bdf8" strokeWidth={2.2} strokeLinecap="round" />
        <path d="M10 56 Q20 52 26 58" fill="none" stroke="#a78bfa" strokeWidth={2} strokeLinecap="round" />
      </g>
    );
  }
  return (
    <g className="pet-emote-float">
      <path d="M102 12 L104.5 18 L111 20 L104.5 22 L102 28 L99.5 22 L93 20 L99.5 18 Z" fill="#fde047" />
    </g>
  );
};

export const PetSvg: React.FC<PetSvgProps> = ({
  skin,
  mood,
  size = 84,
  accentHex = "#34d399",
  companionTag,
  client,
  emote,
  facing = 1,
  accessories = [],
}) => {
  const safeSkin = ["cyber", "ink", "spirit", "pixel"].includes(skin) ? skin : "cyber";
  const role = resolveRoleKind(client, companionTag);
  const theme = getRoleTheme(role, accentHex);
  const uid = `${role}-${(companionTag || "pip").replace(/[^a-zA-Z0-9_-]/g, "")}`;
  const flipTransform = facing < 0 ? "translate(128 0) scale(-1 1)" : undefined;

  return (
    <svg
      className={`pet-svg skin-${safeSkin} role-${role} mood-${mood} ${
        emote ? `emote-${emote}` : ""
      }`}
      viewBox="0 0 128 128"
      width={size}
      height={size}
      aria-label={companionTag || client || "pip"}
      data-role={role}
    >
      <g transform={flipTransform}>
      {safeSkin === "ink" ? (
        <>
          <defs>
            <radialGradient id={`ink-paper-${uid}`} cx="40%" cy="30%" r="70%">
              <stop offset="0%" stopColor="#ffffff" />
              <stop offset="100%" stopColor={theme.bellyBot} />
            </radialGradient>
            <linearGradient id={`ink-head-${uid}`} x1="0%" y1="0%" x2="100%" y2="100%">
              <stop offset="0%" stopColor={theme.bodyTop} />
              <stop offset="100%" stopColor={theme.bodyBot} />
            </linearGradient>
          </defs>
          <ellipse cx={64} cy={114} rx={28} ry={5.5} fill="rgba(15,23,42,0.3)" className="pet-shadow" />
          <g className="pet-body-group">
            <path d="M84 76 Q116 60 112 82 Q100 92 83 88 Z" fill={theme.wingFill} className="pet-tail" />
            <circle cx={64} cy={68} r={38} fill={`url(#ink-paper-${uid})`} stroke={theme.bodyMid} strokeWidth={2.4} />
            <path
              d="M27 63 C27 36 47 28 64 28 C81 28 101 36 101 63 C87 51 78 48 64 48 C50 48 41 51 27 63 Z"
              fill={`url(#ink-head-${uid})`}
            />
            <ellipse cx={29} cy={73} rx={8} ry={14} fill={theme.wingFill} transform="rotate(14 29 73)" className="pet-wing-l" />
            <ellipse cx={99} cy={73} rx={8} ry={14} fill={theme.wingFill} transform="rotate(-14 99 73)" className="pet-wing-r" />
            <circle cx={40} cy={70} r={5.5} fill="#ef4444" opacity={0.34} />
            <circle cx={88} cy={70} r={5.5} fill="#ef4444" opacity={0.34} />
            <Eyes mood={mood} lx={51} rx={77} y={63} iris={theme.accent} happyColor="#0f172a" />
            <path d="M59 68 Q64 65 69 68 L64 76 Z" fill="#f59e0b" />
            <RoleAccessories theme={theme} mood={mood} />
            <WardrobeAccessories items={accessories} accent={theme.accent} />
          </g>
        </>
      ) : safeSkin === "pixel" ? (
        <>
          <rect x={36} y={112} width={56} height={5} fill="rgba(99,132,255,0.28)" className="pet-shadow" />
          <g className="pet-body-group" shapeRendering="crispEdges">
            <rect x={42} y={26} width={44} height={10} fill={theme.bodyTop} />
            <rect x={32} y={36} width={64} height={48} fill={theme.bodyMid} />
            <rect x={38} y={84} width={52} height={16} fill={theme.bodyBot} />
            <rect x={42} y={64} width={44} height={32} fill={theme.bellyTop} />
            <rect x={22} y={52} width={10} height={26} fill={theme.accent} className="pet-wing-l" />
            <rect x={96} y={52} width={10} height={26} fill={theme.secondaryAccent} className="pet-wing-r" />
            <rect x={100} y={70} width={16} height={10} fill={theme.accent} className="pet-tail" />
            <rect x={58} y={16} width={10} height={10} fill={mood === "waiting" ? "#f59e0b" : theme.accent} />
            <rect x={58} y={58} width={12} height={8} fill="#fbbf24" />
            <rect x={48} y={100} width={8} height={8} fill="#f59e0b" />
            <rect x={72} y={100} width={8} height={8} fill="#f59e0b" />
            <Eyes mood={mood} lx={50} rx={78} y={51} iris={theme.accent} happyColor={theme.accent} />
            <RoleAccessories theme={theme} mood={mood} />
            <WardrobeAccessories items={accessories} accent={theme.accent} />
          </g>
        </>
      ) : safeSkin === "spirit" ? (
        <>
          <defs>
            <radialGradient id={`sp-core-${uid}`} cx="35%" cy="30%" r="70%">
              <stop offset="0%" stopColor={mood === "waiting" ? "#fde68a" : theme.bellyTop} />
              <stop offset="52%" stopColor={mood === "waiting" ? "#f59e0b" : theme.accent} />
              <stop offset="100%" stopColor={theme.bodyBot} />
            </radialGradient>
          </defs>
          <ellipse cx={64} cy={113} rx={24} ry={4.5} fill="rgba(99,102,241,0.3)" className="pet-shadow" />
          <g className="pet-body-group">
            <ellipse
              cx={64}
              cy={66}
              rx={50}
              ry={18}
              fill="none"
              stroke={theme.accent}
              strokeWidth={2.2}
              opacity={0.68}
              transform="rotate(-18 64 66)"
              className="pet-wing-l"
            />
            <circle
              cx={64}
              cy={66}
              r={32}
              fill={`url(#sp-core-${uid})`}
              stroke="rgba(255,255,255,0.45)"
              strokeWidth={1.6}
            />
            <Eyes mood={mood} lx={53} rx={75} y={65} iris="#ffffff" happyColor="#ffffff" />
            <RoleAccessories theme={theme} mood={mood} />
            <WardrobeAccessories items={accessories} accent={theme.accent} />
          </g>
        </>
      ) : (
        <>
          <defs>
            <linearGradient id={`cy-body-${uid}`} x1="0%" y1="0%" x2="100%" y2="100%">
              <stop offset="0%" stopColor={theme.bodyTop} />
              <stop offset="60%" stopColor={theme.bodyMid} />
              <stop offset="100%" stopColor={theme.bodyBot} />
            </linearGradient>
            <radialGradient id={`cy-belly-${uid}`} cx="50%" cy="35%" r="65%">
              <stop offset="0%" stopColor={theme.bellyTop} />
              <stop offset="100%" stopColor={theme.bellyBot} />
            </radialGradient>
          </defs>
          <ellipse cx={64} cy={114} rx={26} ry={5} fill="rgba(0,0,0,0.28)" className="pet-shadow" />
          <g className="pet-body-group">
            {/* Distinct tail silhouette per archetype */}
            {role === "antigravity" || role === "gemini" ? (
              <path
                d="M84 78 L116 64 L106 82 L117 92 L84 91 Z"
                fill={theme.wingFill}
                stroke={theme.secondaryAccent}
                strokeWidth={1.6}
                className="pet-tail"
              />
            ) : role === "dsh" || role === "opencode" ? (
              <path
                d="M84 82 Q115 74 114 91 Q98 98 84 92 Z"
                fill={theme.wingFill}
                stroke={theme.accent}
                strokeWidth={1.6}
                className="pet-tail"
              />
            ) : (
              <path
                d="M84 82 Q112 68 118 86 Q106 94 84 92 Z"
                fill={theme.wingFill}
                stroke={theme.accent}
                strokeWidth={1.6}
                className="pet-tail"
              />
            )}

            {/* Antenna only on pip / codex */}
            {(role === "pip" || role === "codex") && (
              <>
                <path d="M64 14 Q67 6 73 10" fill="none" stroke={theme.accent} strokeWidth={2.2} strokeLinecap="round" />
                <circle cx={74} cy={10} r={3.6} fill={mood === "waiting" ? "#f59e0b" : theme.accent} />
              </>
            )}

            {/* Body */}
            <path
              d={
                role === "codex"
                  ? "M31 71 C31 41 44 30 64 30 C84 30 97 41 97 71 C97 96 84 106 64 106 C44 106 31 96 31 71 Z"
                  : "M32 72 C32 42 46 31 64 31 C82 31 96 42 96 72 C96 95 83 106 64 106 C45 106 32 95 32 72 Z"
              }
              fill={`url(#cy-body-${uid})`}
              stroke={theme.accent}
              strokeOpacity={0.48}
              strokeWidth={1.5}
            />
            <path
              d="M40 78 C40 61 51 56 64 56 C77 56 88 61 88 78 C88 94 78 102 64 102 C50 102 40 94 40 78 Z"
              fill={`url(#cy-belly-${uid})`}
              opacity={0.96}
            />
            <path
              d="M30 62 C15 67 16 86 31 89 C34 80 34 70 30 62 Z"
              fill={theme.wingFill}
              stroke={theme.accent}
              strokeWidth={1.6}
              className="pet-wing-l"
            />
            <path
              d="M98 62 C113 67 112 86 97 89 C94 80 94 70 98 62 Z"
              fill={theme.wingFill}
              stroke={theme.secondaryAccent}
              strokeWidth={1.6}
              className="pet-wing-r"
            />
            <ellipse cx={39} cy={67} rx={5.5} ry={3.2} fill="#f472b6" opacity={mood === "happy" ? 0.65 : 0.34} />
            <ellipse cx={89} cy={67} rx={5.5} ry={3.2} fill="#f472b6" opacity={mood === "happy" ? 0.65 : 0.34} />
            <Eyes mood={mood} lx={50} rx={78} y={57} iris={theme.accent} happyColor={theme.accent} />
            <path d="M58 63 Q64 60 70 63 Q67 71 64 72 Q61 71 58 63 Z" fill="#fbbf24" stroke="#d97706" strokeWidth={0.9} />
            <RoleAccessories theme={theme} mood={mood} />
            <WardrobeAccessories items={accessories} accent={theme.accent} />
            <ellipse cx={50} cy={106} rx={7} ry={3.5} fill="#f59e0b" />
            <ellipse cx={78} cy={106} rx={7} ry={3.5} fill="#f59e0b" />
          </g>
        </>
      )}
      </g>
      <EmoteOverlay emote={emote} />
    </svg>
  );
};
