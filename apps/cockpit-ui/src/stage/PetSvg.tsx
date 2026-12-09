import React from "react";

interface PetSvgProps {
  skin: string;
  mood: string;
  size?: number;
  accentHex?: string;
  companionTag?: string;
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

export const PetSvg: React.FC<PetSvgProps> = ({
  skin,
  mood,
  size = 84,
  accentHex = "#34d399",
  companionTag,
}) => {
  const safeSkin = ["cyber", "ink", "spirit", "pixel"].includes(skin) ? skin : "cyber";
  const isCompanion = Boolean(companionTag && companionTag !== "pip");

  return (
    <svg
      className={`pet-svg skin-${safeSkin} mood-${mood}`}
      viewBox="0 0 128 128"
      width={size}
      height={size}
      aria-label={companionTag || "pip"}
    >
      {safeSkin === "ink" ? (
        <>
          <defs>
            <radialGradient id={`ink-paper-${companionTag || "pip"}`} cx="40%" cy="30%" r="70%">
              <stop offset="0%" stopColor="#ffffff" />
              <stop offset="100%" stopColor="#e2e8f0" />
            </radialGradient>
            <linearGradient id={`ink-head-${companionTag || "pip"}`} x1="0%" y1="0%" x2="100%" y2="100%">
              <stop offset="0%" stopColor="#334155" />
              <stop offset="100%" stopColor="#0f172a" />
            </linearGradient>
          </defs>
          <ellipse cx={64} cy={114} rx={28} ry={5.5} fill="rgba(15,23,42,0.3)" className="pet-shadow" />
          <g className="pet-body-group">
            <path d="M84 76 Q116 60 112 82 Q100 92 83 88 Z" fill="#1e3a5f" className="pet-tail" />
            <circle cx={64} cy={68} r={38} fill={`url(#ink-paper-${companionTag || "pip"})`} stroke="#1e293b" strokeWidth={2.4} />
            <path d="M27 63 C27 36 47 28 64 28 C81 28 101 36 101 63 C87 51 78 48 64 48 C50 48 41 51 27 63 Z" fill={`url(#ink-head-${companionTag || "pip"})`} />
            <ellipse cx={29} cy={73} rx={8} ry={14} fill="#1e3a5f" transform="rotate(14 29 73)" className="pet-wing-l" />
            <ellipse cx={99} cy={73} rx={8} ry={14} fill="#1e3a5f" transform="rotate(-14 99 73)" className="pet-wing-r" />
            <circle cx={40} cy={70} r={5.5} fill="#ef4444" opacity={0.38} />
            <circle cx={88} cy={70} r={5.5} fill="#ef4444" opacity={0.38} />
            <Eyes mood={mood} lx={51} rx={77} y={63} iris={accentHex} happyColor="#0f172a" />
            <path d="M59 68 Q64 65 69 68 L64 76 Z" fill="#f59e0b" />
          </g>
        </>
      ) : safeSkin === "pixel" ? (
        <>
          <rect x={36} y={112} width={56} height={5} fill="rgba(99,132,255,0.28)" className="pet-shadow" />
          <g className="pet-body-group" shapeRendering="crispEdges">
            <rect x={42} y={26} width={44} height={10} fill="#1e293b" />
            <rect x={32} y={36} width={64} height={48} fill="#1e293b" />
            <rect x={38} y={84} width={52} height={16} fill="#1e293b" />
            <rect x={42} y={64} width={44} height={32} fill="#f1f5f9" />
            <rect x={22} y={52} width={10} height={26} fill={accentHex} />
            <rect x={96} y={52} width={10} height={26} fill="#8b5cf6" />
            <rect x={100} y={70} width={16} height={10} fill={accentHex} />
            <rect x={58} y={16} width={10} height={10} fill={mood === "waiting" ? "#f59e0b" : accentHex} />
            <rect x={58} y={58} width={12} height={8} fill="#fbbf24" />
            <rect x={48} y={100} width={8} height={8} fill="#f59e0b" />
            <rect x={72} y={100} width={8} height={8} fill="#f59e0b" />
            <rect x={44} y={45} width={11} height={11} fill={mood === "waiting" ? "#fbbf24" : accentHex} />
            <rect x={73} y={45} width={11} height={11} fill={mood === "waiting" ? "#fbbf24" : accentHex} />
            <rect x={46} y={47} width={4} height={4} fill="#ffffff" />
            <rect x={75} y={47} width={4} height={4} fill="#ffffff" />
          </g>
        </>
      ) : safeSkin === "spirit" ? (
        <>
          <defs>
            <radialGradient id={`sp-core-${companionTag || "pip"}`} cx="35%" cy="30%" r="70%">
              <stop offset="0%" stopColor={mood === "waiting" ? "#fde68a" : "#bae6fd"} />
              <stop offset="52%" stopColor={mood === "waiting" ? "#f59e0b" : accentHex} />
              <stop offset="100%" stopColor="#1e1b4b" />
            </radialGradient>
          </defs>
          <ellipse cx={64} cy={113} rx={24} ry={4.5} fill="rgba(99,102,241,0.3)" className="pet-shadow" />
          <g className="pet-body-group">
            <ellipse cx={64} cy={66} rx={50} ry={18} fill="none" stroke={accentHex} strokeWidth={2.2} opacity={0.68} transform="rotate(-18 64 66)" />
            <circle cx={64} cy={66} r={32} fill={`url(#sp-core-${companionTag || "pip"})`} stroke="rgba(255,255,255,0.45)" strokeWidth={1.6} />
            <Eyes mood={mood} lx={53} rx={75} y={65} iris="#ffffff" happyColor="#ffffff" />
          </g>
        </>
      ) : (
        <>
          <defs>
            <linearGradient id={`cy-body-${companionTag || "pip"}`} x1="0%" y1="0%" x2="100%" y2="100%">
              <stop offset="0%" stopColor="#26334d" />
              <stop offset="60%" stopColor="#141c2e" />
              <stop offset="100%" stopColor="#090d16" />
            </linearGradient>
            <radialGradient id={`cy-belly-${companionTag || "pip"}`} cx="50%" cy="35%" r="65%">
              <stop offset="0%" stopColor="#ffffff" />
              <stop offset="100%" stopColor="#cbd5e1" />
            </radialGradient>
          </defs>
          <ellipse cx={64} cy={114} rx={26} ry={5} fill="rgba(0,0,0,0.28)" className="pet-shadow" />
          <g className="pet-body-group">
            <path d="M84 82 Q112 68 118 86 Q106 94 84 92 Z" fill="#131c30" stroke={accentHex} strokeWidth={1.6} className="pet-tail" />
            <path d="M64 14 Q67 6 73 10" fill="none" stroke="#94a3b8" strokeWidth={2.2} strokeLinecap="round" />
            <circle cx={74} cy={10} r={3.6} fill={mood === "waiting" ? "#f59e0b" : accentHex} />
            <path
              d="M32 72 C32 42 46 31 64 31 C82 31 96 42 96 72 C96 95 83 106 64 106 C45 106 32 95 32 72 Z"
              fill={`url(#cy-body-${companionTag || "pip"})`}
              stroke="rgba(148,163,184,0.35)"
              strokeWidth={1.4}
            />
            <path
              d="M40 78 C40 61 51 56 64 56 C77 56 88 61 88 78 C88 94 78 102 64 102 C50 102 40 94 40 78 Z"
              fill={`url(#cy-belly-${companionTag || "pip"})`}
              opacity={0.96}
            />
            {isCompanion && (
              <path
                d="M43 72 Q64 78 85 72 L81 79 Q64 84 47 79 Z"
                fill={accentHex}
                opacity={0.92}
              />
            )}
            <path d="M30 62 C15 67 16 86 31 89 C34 80 34 70 30 62 Z" fill="#16223b" stroke={accentHex} strokeWidth={1.6} className="pet-wing-l" />
            <path d="M98 62 C113 67 112 86 97 89 C94 80 94 70 98 62 Z" fill="#16223b" stroke="#a855f7" strokeWidth={1.6} className="pet-wing-r" />
            <ellipse cx={39} cy={67} rx={5.5} ry={3.2} fill="#f472b6" opacity={mood === "happy" ? 0.65 : 0.34} />
            <ellipse cx={89} cy={67} rx={5.5} ry={3.2} fill="#f472b6" opacity={mood === "happy" ? 0.65 : 0.34} />
            <Eyes mood={mood} lx={50} rx={78} y={57} iris={accentHex} happyColor="#34d399" />
            <path d="M58 63 Q64 60 70 63 Q67 71 64 72 Q61 71 58 63 Z" fill="#fbbf24" stroke="#d97706" strokeWidth={0.9} />
            {mood === "working" && (
              <rect x={37} y={48} width={54} height={17} rx={8.5} fill="rgba(56,189,248,0.22)" stroke="#38bdf8" strokeWidth={1.8} />
            )}
            <path d="M53 104 L51 110 M56 104 L56 110 M72 104 L72 110 M75 104 L77 110" stroke="#fbbf24" strokeWidth={2.5} strokeLinecap="round" />
          </g>
        </>
      )}
    </svg>
  );
};
