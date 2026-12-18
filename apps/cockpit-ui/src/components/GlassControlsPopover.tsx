import React, { useEffect, useRef, useState } from "react";
import type { HudSettings } from "../contracts/types";
import type { Lang } from "../lib/i18n";

export type GlassThemeMode = HudSettings["theme"];

export const GLASS_PREFS_STORAGE_KEY = "mapleos.visual.glass.v1";

export interface GlassVisualPrefs {
  brightness: number; // 0.85 - 1.2
  opacity: number; // 0.5 - 0.96
  blurPx: number; // 8 - 36
  shadowLift: number; // 0 - 1.8
  vignette: number; // 0 - 0.35
}

export const DEFAULT_GLASS_PREFS: GlassVisualPrefs = {
  brightness: 1.0,
  opacity: 0.78,
  blurPx: 24,
  shadowLift: 1.0,
  vignette: 0.05,
};

function clamp(n: number, min: number, max: number, fallback: number): number {
  if (!Number.isFinite(n)) return fallback;
  return Math.min(max, Math.max(min, n));
}

export function loadGlassPrefs(): GlassVisualPrefs {
  try {
    const raw = window.localStorage.getItem(GLASS_PREFS_STORAGE_KEY);
    if (!raw) return { ...DEFAULT_GLASS_PREFS };
    const parsed = JSON.parse(raw) as Partial<GlassVisualPrefs>;
    return {
      brightness: clamp(Number(parsed.brightness), 0.85, 1.2, DEFAULT_GLASS_PREFS.brightness),
      opacity: clamp(Number(parsed.opacity), 0.5, 0.96, DEFAULT_GLASS_PREFS.opacity),
      blurPx: clamp(Number(parsed.blurPx), 8, 36, DEFAULT_GLASS_PREFS.blurPx),
      shadowLift: clamp(Number(parsed.shadowLift), 0, 1.8, DEFAULT_GLASS_PREFS.shadowLift),
      vignette: clamp(Number(parsed.vignette), 0, 0.35, DEFAULT_GLASS_PREFS.vignette),
    };
  } catch {
    return { ...DEFAULT_GLASS_PREFS };
  }
}

export function applyGlassPrefs(prefs: GlassVisualPrefs): void {
  const root = document.documentElement;
  root.style.setProperty("--glass-brightness", String(prefs.brightness.toFixed(2)));
  root.style.setProperty("--glass-opacity", String(prefs.opacity.toFixed(2)));
  root.style.setProperty("--glass-blur", `${Math.round(prefs.blurPx)}px`);
  root.style.setProperty("--glass-shadow-lift", String(prefs.shadowLift.toFixed(2)));
  root.style.setProperty("--glass-vignette", String(prefs.vignette.toFixed(2)));
}

export function saveGlassPrefs(prefs: GlassVisualPrefs): void {
  applyGlassPrefs(prefs);
  try {
    window.localStorage.setItem(GLASS_PREFS_STORAGE_KEY, JSON.stringify(prefs));
  } catch {
    // ignore storage quota errors in restricted webviews
  }
}

interface GlassControlsPopoverProps {
  lang: Lang;
  themeMode: GlassThemeMode;
  prefs: GlassVisualPrefs;
  onChangePrefs: (next: GlassVisualPrefs) => void;
  onChangeTheme: (mode: GlassThemeMode) => void;
}

/**
 * Compact iOS Frosted Glass visual tuning popover for the Cockpit header:
 * brightness, surface translucency, backdrop blur, shadow lift, ambient vignette, and theme mode.
 */
export const GlassControlsPopover: React.FC<GlassControlsPopoverProps> = ({
  lang,
  themeMode,
  prefs,
  onChangePrefs,
  onChangeTheme,
}) => {
  const zh = lang === "zh";
  const [open, setOpen] = useState(false);
  const wrapRef = useRef<HTMLDivElement | null>(null);

  useEffect(() => {
    if (!open) return;
    const onDown = (e: MouseEvent) => {
      if (wrapRef.current && !wrapRef.current.contains(e.target as Node)) {
        setOpen(false);
      }
    };
    const onKey = (e: KeyboardEvent) => {
      if (e.key === "Escape") setOpen(false);
    };
    window.addEventListener("mousedown", onDown);
    window.addEventListener("keydown", onKey);
    return () => {
      window.removeEventListener("mousedown", onDown);
      window.removeEventListener("keydown", onKey);
    };
  }, [open]);

  const updateField = <K extends keyof GlassVisualPrefs>(key: K, value: GlassVisualPrefs[K]) => {
    onChangePrefs({ ...prefs, [key]: value });
  };

  return (
    <div ref={wrapRef} className="glass-popover-wrap">
      <button
        type="button"
        className={`md-btn sm${open ? " primary" : ""}`}
        aria-expanded={open}
        onClick={() => setOpen((v) => !v)}
        title={zh ? "调节毛玻璃外观与光影参数" : "Adjust frosted glass visuals"}
      >
        {zh ? "外观" : "Glass"}
      </button>

      {open && (
        <div className="glass-popover" role="dialog" aria-label={zh ? "毛玻璃视觉调节" : "Frosted Glass Controls"}>
          <div className="glass-popover-head">
            <strong>{zh ? "iOS 毛玻璃视觉" : "Frosted Glass"}</strong>
            <button
              type="button"
              className="hud-approval-toggle"
              onClick={() => onChangePrefs({ ...DEFAULT_GLASS_PREFS })}
            >
              {zh ? "恢复默认" : "Reset"}
            </button>
          </div>

          <div className="glass-seg-row" role="group" aria-label={zh ? "主题模式" : "Theme mode"}>
            {(
              [
                { id: "light", label: zh ? "浅色" : "Light" },
                { id: "dark", label: zh ? "深色" : "Dark" },
                { id: "auto", label: zh ? "跟随系统" : "Auto" },
              ] as const
            ).map((opt) => (
              <button
                key={opt.id}
                type="button"
                className={`glass-seg-btn${themeMode === opt.id ? " active" : ""}`}
                onClick={() => onChangeTheme(opt.id)}
              >
                {opt.label}
              </button>
            ))}
          </div>

          <label className="glass-slider-row">
            <div className="row-between">
              <span>{zh ? "画面亮度" : "Brightness"}</span>
              <span className="mono tabular-nums muted">{Math.round(prefs.brightness * 100)}%</span>
            </div>
            <input
              type="range"
              min={0.85}
              max={1.2}
              step={0.01}
              value={prefs.brightness}
              onChange={(e) => updateField("brightness", Number(e.target.value))}
            />
          </label>

          <label className="glass-slider-row">
            <div className="row-between">
              <span>{zh ? "毛玻璃不透明度" : "Glass Opacity"}</span>
              <span className="mono tabular-nums muted">{Math.round(prefs.opacity * 100)}%</span>
            </div>
            <input
              type="range"
              min={0.5}
              max={0.96}
              step={0.01}
              value={prefs.opacity}
              onChange={(e) => updateField("opacity", Number(e.target.value))}
            />
          </label>

          <label className="glass-slider-row">
            <div className="row-between">
              <span>{zh ? "高斯模糊强度" : "Backdrop Blur"}</span>
              <span className="mono tabular-nums muted">{Math.round(prefs.blurPx)}px</span>
            </div>
            <input
              type="range"
              min={8}
              max={36}
              step={1}
              value={prefs.blurPx}
              onChange={(e) => updateField("blurPx", Number(e.target.value))}
            />
          </label>

          <label className="glass-slider-row">
            <div className="row-between">
              <span>{zh ? "阴影层次提升" : "Shadow Lift"}</span>
              <span className="mono tabular-nums muted">{prefs.shadowLift.toFixed(2)}×</span>
            </div>
            <input
              type="range"
              min={0}
              max={1.8}
              step={0.05}
              value={prefs.shadowLift}
              onChange={(e) => updateField("shadowLift", Number(e.target.value))}
            />
          </label>

          <label className="glass-slider-row">
            <div className="row-between">
              <span>{zh ? "边缘暗角氛围" : "Ambient Vignette"}</span>
              <span className="mono tabular-nums muted">{Math.round(prefs.vignette * 100)}%</span>
            </div>
            <input
              type="range"
              min={0}
              max={0.35}
              step={0.01}
              value={prefs.vignette}
              onChange={(e) => updateField("vignette", Number(e.target.value))}
            />
          </label>
        </div>
      )}
    </div>
  );
};
