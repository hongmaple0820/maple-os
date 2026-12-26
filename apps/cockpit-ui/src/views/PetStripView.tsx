import React, { useCallback, useEffect, useMemo, useRef, useState } from "react";
import type { HudSettings } from "../contracts/types";
import type {
  InstalledPetPack,
  PaperPlaneFlight,
  PetActor,
  PetStageState,
} from "../lib/apiTypes";
import { DeckClient } from "../lib/client";
import { fmtClientLabel } from "../lib/format";
import { normalizeLang } from "../lib/i18n";
import {
  focusCockpitTarget,
  onTauriStageEvent,
  resolveDaemonConnection,
  sendStageMsg,
  toggleWindow,
} from "../lib/tauriBridge";
import { PetPackPlayer } from "../stage/PetPackPlayer";
import { PetSvg } from "../stage/PetSvg";

function resolvePetDisplayName(pet: PetActor): string {
  const raw = (pet.displayName ?? "").trim();
  if (raw && raw !== "羽伴") return raw;
  if (pet.petId === "pip") return "小鹊 · Pip";
  return fmtClientLabel(pet.client || pet.petId);
}

interface ActivePlanePos {
  id: string;
  x: number;
  y: number;
  summary: string;
  delivered: boolean;
}

interface LocalPhysicsBody {
  x: number;
  y: number;
  vx: number;
  vy: number;
  facing: number;
  airborne: boolean;
}

interface ContextMenuState {
  petId: string;
  x: number;
  y: number;
}

const STRIP_BASE_HEIGHT = 180;
const STRIP_EXPANDED_HEIGHT = 340;
const GRAVITY_PX_S2 = -980;
const MAX_AIR_Y = 230;

export interface PetStripViewProps {
  /** Transparent OBS Browser Source overlay mode (`/#/pet-obs`): hides chrome & disables dragging. */
  obsMode?: boolean;
}

export const PetStripView: React.FC<PetStripViewProps> = ({ obsMode = false }) => {
  const [client, setClient] = useState<DeckClient | null>(null);
  const [stage, setStage] = useState<PetStageState>({
    focusShield: false,
    pets: [],
    activePlanes: [],
  });
  const [settings, setSettings] = useState<HudSettings | null>(null);
  const [packs, setPacks] = useState<InstalledPetPack[]>([]);
  const [draggingId, setDraggingId] = useState<string | null>(null);
  const [localBodies, setLocalBodies] = useState<Record<string, LocalPhysicsBody>>({});
  const [planePositions, setPlanePositions] = useState<ActivePlanePos[]>([]);
  const [contextMenu, setContextMenu] = useState<ContextMenuState | null>(null);

  const rootRef = useRef<HTMLDivElement | null>(null);
  const localBodiesRef = useRef<Record<string, LocalPhysicsBody>>({});
  localBodiesRef.current = localBodies;
  const dragMetaRef = useRef<{
    petId: string;
    startX: number;
    startY: number;
    startTime: number;
    lastX: number;
    lastY: number;
    lastTime: number;
    vx: number;
    vy: number;
    moved: boolean;
  } | null>(null);
  const stripExpandedRef = useRef(false);

  const lang = normalizeLang(settings?.language);
  const zh = lang === "zh";

  const reportHitRects = useCallback(() => {
    const root = rootRef.current;
    if (!root) return;
    const rects = Array.from(root.querySelectorAll<HTMLElement>("[data-hit-id]")).map(
      (el) => {
        const r = el.getBoundingClientRect();
        return {
          id: el.dataset.hitId || "pet",
          x: Math.round(r.left),
          y: Math.round(r.top),
          w: Math.round(r.width),
          h: Math.round(r.height),
          interactive: true,
        };
      }
    );
    void sendStageMsg({
      cmd: "update_hit_rects",
      monitorId: "primary",
      windowRole: "pet-strip",
      rects,
    });
  }, []);

  const setStripHeight = useCallback(
    (expanded: boolean) => {
      if (stripExpandedRef.current === expanded) return;
      stripExpandedRef.current = expanded;
      void sendStageMsg({
        cmd: "resize_pet_strip",
        monitorId: "primary",
        heightPx: expanded ? STRIP_EXPANDED_HEIGHT : STRIP_BASE_HEIGHT,
        expandedForDrag: expanded,
      });
      // Re-report hit rects after OS resize completes to eliminate stale hit-rect click-through lock
      setTimeout(reportHitRects, 80);
      setTimeout(reportHitRects, 220);
    },
    [reportHitRects]
  );

  const loadSnapshot = useCallback(async (dc: DeckClient, refreshPacks: boolean) => {
    try {
      const [snap, packsRes] = await Promise.all([
        dc.getSnapshot("24h"),
        refreshPacks ? dc.listPetPacks().catch(() => null) : Promise.resolve(null),
      ]);
      if (snap.pets) setStage(snap.pets);
      setSettings(snap.settings);
      if (packsRes) setPacks(packsRes.packs);
      const rawTheme = snap.settings.theme ?? "light";
      const isLight =
        rawTheme === "light" ||
        (rawTheme === "auto" &&
          Boolean(window.matchMedia?.("(prefers-color-scheme: light)").matches));
      document.documentElement.dataset.theme = isLight ? "light" : "dark";
    } catch {
      // Keep last known stage without fabricating fake actors
    }
  }, []);

  useEffect(() => {
    let raf1 = 0;
    let raf2 = 0;
    raf1 = requestAnimationFrame(() => {
      raf2 = requestAnimationFrame(() => {
        void sendStageMsg({
          cmd: "stage_ready",
          monitorId: "primary",
          windowRole: "pet-strip",
        });
      });
    });

    let alive = true;
    let stopSse: (() => void) | null = null;
    let unlistenStage: (() => void) | null = null;
    let debounceTimer: ReturnType<typeof setTimeout> | null = null;

    const boot = async () => {
      unlistenStage = await onTauriStageEvent((msg) => {
        if (!alive) return;
        if (msg.evt === "focus_shield_state") {
          setStage((prev) => ({ ...prev, focusShield: msg.active }));
          if (msg.active) setContextMenu(null);
        }
      });

      const conn = await resolveDaemonConnection();
      if (!alive || !conn) return;
      const dc = new DeckClient(conn.baseUrl, conn.token);
      setClient(dc);
      await loadSnapshot(dc, true);
      stopSse = dc.connectEvents({
        onEvent: (evt, data) => {
          if (!alive) return;
          if (evt === "pets" && data && typeof data === "object" && "stage" in data) {
            const payload = data as { stage?: PetStageState | null; action?: string };
            if (payload.stage) {
              setStage(payload.stage);
              if (payload.action === "pack-imported" || payload.action === "pack-deleted") {
                void dc.listPetPacks().then((r) => alive && setPacks(r.packs)).catch(() => {});
              }
              return;
            }
          }
          if (evt === "pets" || evt === "settings" || evt === "asks") {
            if (debounceTimer) clearTimeout(debounceTimer);
            debounceTimer = setTimeout(() => {
              if (alive) void loadSnapshot(dc, evt === "pets");
            }, 120);
          }
        },
      });
    };

    void boot();
    return () => {
      alive = false;
      if (debounceTimer) clearTimeout(debounceTimer);
      cancelAnimationFrame(raf1);
      cancelAnimationFrame(raf2);
      stopSse?.();
      unlistenStage?.();
    };
  }, [loadSnapshot]);

  // Keep ResizeObserver + window resize synced with HitRectRegistry (CRITICAL click-through fix)
  useEffect(() => {
    reportHitRects();
    const ro = new ResizeObserver(() => reportHitRects());
    if (rootRef.current) ro.observe(rootRef.current);
    const onResize = () => reportHitRects();
    window.addEventListener("resize", onResize);
    return () => {
      ro.disconnect();
      window.removeEventListener("resize", onResize);
    };
  }, [stage, localBodies, contextMenu, draggingId, reportHitRects]);

  const hasLocalAirborne = useMemo(
    () => Object.values(localBodies).some((b) => b.airborne),
    [localBodies]
  );

  // Manage expanded strip height cleanly for drag, airborne bounce, or context menu
  useEffect(() => {
    const shouldExpand = draggingId !== null || hasLocalAirborne || contextMenu !== null;
    setStripHeight(shouldExpand);
  }, [draggingId, hasLocalAirborne, contextMenu, setStripHeight]);

  // Strict 0-FPS idle stop: rAF runs ONLY while paper planes fly, dragging, or airborne 2D bounce
  useEffect(() => {
    const planes: PaperPlaneFlight[] = stage.activePlanes ?? [];
    const needsRaf = planes.length > 0 || draggingId !== null || hasLocalAirborne;
    window.__magpiePetStageRafRunning = needsRaf;
    if (!needsRaf) {
      setPlanePositions([]);
      return;
    }

    let rafId = 0;
    let lastTs = performance.now();

    const step = (ts: number) => {
      const dt = Math.min(0.05, Math.max(0.001, (ts - lastTs) / 1000));
      lastTs = ts;
      const now = Date.now();
      const stageW = rootRef.current?.clientWidth || 960;
      const maxX = Math.max(56, stageW - 56);

      // 1. Advance local 2D throw/gravity/bounce bodies
      const curBodies = localBodiesRef.current;
      let anyStillAirborne = false;
      let changedBody = false;
      const nextBodies: Record<string, LocalPhysicsBody> = { ...curBodies };

      for (const [pid, body] of Object.entries(curBodies)) {
        if (!body.airborne || pid === draggingId) continue;
        changedBody = true;
        let { x, y, vx, vy, facing } = body;
        vy += GRAVITY_PX_S2 * dt;
        x += vx * dt;
        y += vy * dt;

        if (x <= 56) {
          x = 56;
          vx = Math.abs(vx) * 0.72;
        } else if (x >= maxX) {
          x = maxX;
          vx = -Math.abs(vx) * 0.72;
        }
        if (y > MAX_AIR_Y) {
          y = MAX_AIR_Y;
          vy = -Math.abs(vy) * 0.4;
        }
        if (Math.abs(vx) > 4) facing = vx >= 0 ? 1 : -1;

        let airborne = true;
        if (y <= 0) {
          y = 0;
          const rebound = Math.abs(vy) * 0.44;
          if (rebound > 70) {
            vy = rebound;
            vx *= 0.8;
          } else {
            vy = 0;
            vx = 0;
            airborne = false;
          }
        }
        if (airborne) anyStillAirborne = true;
        nextBodies[pid] = { x, y, vx, vy, facing, airborne };
      }

      if (changedBody) {
        setLocalBodies(nextBodies);
        if (!anyStillAirborne) {
          // Persist settled coordinates cleanly
          for (const [pid, b] of Object.entries(nextBodies)) {
            if (!b.airborne && client) {
              void client.movePet({ petId: pid, x: b.x, y: 0, vx: 0, vy: 0 }).catch(() => {});
            }
          }
        }
      }

      // 2. Advance quadratic Bézier paper planes using LIVE pet positions
      const nextPlanes: ActivePlanePos[] = [];
      for (const p of planes) {
        const elapsed = Math.max(0, now - p.startedAt);
        const dur = Math.max(1, p.durationMs);
        if (elapsed <= dur) {
          const u = elapsed / dur;
          const fromPet = stage.pets.find((a) => a.petId === p.fromPet) ?? stage.pets[0];
          const toPet =
            stage.pets.find((a) => a.client === p.toPet || a.petId === p.toPet) ??
            stage.pets[stage.pets.length - 1];
          const fromLocal = fromPet ? nextBodies[fromPet.petId] : undefined;
          const toLocal = toPet ? nextBodies[toPet.petId] : undefined;
          const x0 = fromLocal?.x ?? fromPet?.x ?? 240;
          const x2 = toLocal?.x ?? toPet?.x ?? 680;
          const cx = (x0 + x2) * 0.5;
          const stageH = rootRef.current?.clientHeight || STRIP_BASE_HEIGHT;
          const y0 = stageH - 72 - (fromLocal?.y ?? fromPet?.y ?? 0);
          const y2 = stageH - 72 - (toLocal?.y ?? toPet?.y ?? 0);
          const cy = Math.max(18, Math.min(y0, y2) - 84);
          const inv = 1 - u;
          const x = inv * inv * x0 + 2 * inv * u * cx + u * u * x2;
          const y = inv * inv * y0 + 2 * inv * u * cy + u * u * y2;
          nextPlanes.push({
            id: p.id,
            x,
            y,
            summary: p.summary,
            delivered: p.delivered !== false,
          });
        }
      }
      setPlanePositions(nextPlanes);

      if (nextPlanes.length > 0 || draggingId !== null || anyStillAirborne) {
        rafId = requestAnimationFrame(step);
      } else {
        window.__magpiePetStageRafRunning = false;
      }
    };

    rafId = requestAnimationFrame(step);
    return () => {
      cancelAnimationFrame(rafId);
      window.__magpiePetStageRafRunning = false;
    };
  }, [stage.activePlanes, stage.pets, draggingId, hasLocalAirborne, client]);

  const anyActiveMotion =
    stage.activePlanes.length > 0 ||
    draggingId !== null ||
    hasLocalAirborne ||
    stage.pets.some(
      (p) =>
        p.mood === "working" ||
        p.mood === "waiting" ||
        p.mood === "happy" ||
        p.mood === "sleep" ||
        Boolean(p.emote)
    );

  const globalSkin = settings?.pet.skin || "cyber";
  const perPetSkin = settings?.pet.perPetSkin ?? {};
  const accessoriesMap = settings?.pet.accessories ?? {};

  const runInteract = async (
    petId: string,
    action: "pet" | "feed" | "sleep" | "wake" | "play" | "dismiss",
    targetPetId?: string
  ) => {
    setContextMenu(null);
    if (!client) return;
    try {
      const res = await client.interactPet({ petId, action, targetPetId, lang });
      if (res.stage) setStage(res.stage);
    } catch {
      // handled gracefully on stage
    }
  };

  const runEmote = async (petId: string, emote: string) => {
    setContextMenu(null);
    if (!client) return;
    try {
      const res = await client.emotePet(petId, emote);
      if (res.stage) setStage(res.stage);
    } catch {
      // ignore
    }
  };

  const finishPointerDrag = (pet: PetActor, e: React.PointerEvent<HTMLDivElement>, cancelled: boolean) => {
    const meta = dragMetaRef.current;
    if (!meta || meta.petId !== pet.petId) return;
    dragMetaRef.current = null;
    setDraggingId(null);
    try {
      (e.currentTarget as HTMLElement).releasePointerCapture(e.pointerId);
    } catch {
      // already released
    }

    const elapsed = performance.now() - meta.startTime;
    if (!cancelled && !meta.moved && elapsed < 260) {
      // Short click/tap -> Pet (摸头) interaction!
      void runInteract(pet.petId, "pet");
      return;
    }

    const cur = localBodiesRef.current[pet.petId];
    const x = cur?.x ?? pet.x;
    const y = cur?.y ?? pet.y ?? 0;
    const vx = cancelled ? 0 : Math.max(-780, Math.min(780, meta.vx));
    const vy = cancelled ? 0 : Math.max(-420, Math.min(680, meta.vy));
    const isAir = y > 2 || Math.abs(vy) > 40;

    setLocalBodies((prev) => ({
      ...prev,
      [pet.petId]: {
        x,
        y,
        vx,
        vy,
        facing: Math.abs(vx) > 4 ? (vx >= 0 ? 1 : -1) : cur?.facing ?? pet.facing ?? 1,
        airborne: isAir,
      },
    }));

    if (client) {
      void client.movePet({ petId: pet.petId, x, y, vx, vy }).catch(() => {});
    }
  };

  const menuPet = contextMenu
    ? stage.pets.find((p) => p.petId === contextMenu.petId) ?? null
    : null;

  return (
    <div
      ref={rootRef}
      data-testid={obsMode ? "pet-obs-stage" : "pet-strip-stage"}
      className={`pet-strip-root ${obsMode ? "obs-mode" : ""} ${
        stage.focusShield && !obsMode ? "focus-shield" : ""
      } ${anyActiveMotion ? "" : "stage-idle"}`}
      onPointerDown={() => {
        if (contextMenu) setContextMenu(null);
      }}
    >
      {/* Paper Plane Flight Layer */}
      <div className="paper-plane-layer">
        {planePositions.map((pl) => (
          <div
            key={pl.id}
            className={`paper-plane-node ${pl.delivered ? "" : "failed"}`}
            style={{ left: pl.x, top: pl.y }}
          >
            <span>{pl.delivered ? "✈" : "⚠"}</span>
            <span>{pl.summary.slice(0, 24)}</span>
          </div>
        ))}
      </div>

      {/* Multi-Pet Actors */}
      {stage.pets.map((pet) => {
        const isPip = pet.petId === "pip";
        const body = localBodies[pet.petId];
        const px = body?.x ?? pet.x;
        const py = body?.y ?? pet.y ?? 0;
        const facing = body?.facing ?? pet.facing ?? 1;
        const isDragging = draggingId === pet.petId;
        const isAirborne = Boolean(body?.airborne || py > 1);
        const petSkin = perPetSkin[pet.petId] || globalSkin;
        const packObj = petSkin.startsWith("pack:")
          ? packs.find((pk) => pk.manifest.id === petSkin.slice(5))
          : undefined;
        const petAccessories = accessoriesMap[pet.petId] ?? [];
        const bubbleOffset = packObj?.manifest.metrics?.bubbleAnchorY
          ? Math.abs(packObj.manifest.metrics.bubbleAnchorY)
          : 118;

        return (
          <React.Fragment key={pet.petId}>
            {pet.bubble && (
              <button
                type="button"
                data-hit-id={`bubble-${pet.petId}`}
                className={`pet-bubble ${
                  pet.mood === "waiting" ? "security-surface pet-bubble-waiting" : ""
                }`}
                style={{ left: isDragging || isAirborne ? px : pet.bubbleX || px, bottom: bubbleOffset + py }}
                onClick={(e) => {
                  e.stopPropagation();
                  if (pet.activeSessionId) {
                    void focusCockpitTarget({
                      domain: "workspace",
                      targetKind: "session",
                      targetId: pet.activeSessionId,
                    });
                  } else if (pet.client && pet.client !== "pip") {
                    void sendStageMsg({
                      cmd: "jump_to_session",
                      sessionId: pet.petId,
                      client: pet.client,
                      projectPath: pet.activeProjectPath || "",
                    });
                  } else {
                    void focusCockpitTarget({ domain: "workspace" });
                  }
                }}
              >
                {pet.bubble}
              </button>
            )}

            <div
              data-hit-id={`pet-${pet.petId}`}
              className={`pet-actor ${isDragging ? "dragging" : ""} ${
                isAirborne ? "airborne" : ""
              } ${typeof pet.quotaTier === "number" ? `quota-tier-${pet.quotaTier}` : ""}`}
              style={{ left: px, bottom: 10 + py }}
              onContextMenu={(e) => {
                if (obsMode) return;
                e.preventDefault();
                e.stopPropagation();
                const stageW = rootRef.current?.clientWidth || 960;
                const menuX = Math.max(12, Math.min(stageW - 196, px - 88));
                setContextMenu({ petId: pet.petId, x: menuX, y: 12 });
              }}
              onPointerDown={(e) => {
                if (obsMode || e.button !== 0) return;
                e.stopPropagation();
                setContextMenu(null);
                setDraggingId(pet.petId);
                (e.currentTarget as HTMLElement).setPointerCapture(e.pointerId);
                const now = performance.now();
                dragMetaRef.current = {
                  petId: pet.petId,
                  startX: e.clientX,
                  startY: e.clientY,
                  startTime: now,
                  lastX: e.clientX,
                  lastY: e.clientY,
                  lastTime: now,
                  vx: 0,
                  vy: 0,
                  moved: false,
                };
              }}
              onPointerMove={(e) => {
                const meta = dragMetaRef.current;
                if (!meta || meta.petId !== pet.petId) return;
                const w = rootRef.current?.clientWidth || 960;
                const h = rootRef.current?.clientHeight || STRIP_EXPANDED_HEIGHT;
                const totalMove = Math.hypot(e.clientX - meta.startX, e.clientY - meta.startY);
                if (totalMove >= 6) meta.moved = true;

                const now = performance.now();
                const dt = Math.max(0.008, (now - meta.lastTime) / 1000);
                const instVx = (e.clientX - meta.lastX) / dt;
                // Screen Y grows down; stage elevation Y grows UP
                const instVy = -(e.clientY - meta.lastY) / dt;
                meta.vx = meta.vx * 0.45 + instVx * 0.55;
                meta.vy = meta.vy * 0.45 + instVy * 0.55;
                meta.lastX = e.clientX;
                meta.lastY = e.clientY;
                meta.lastTime = now;

                const clampedX = Math.max(56, Math.min(w - 56, e.clientX));
                const rawY = h - e.clientY - 52;
                const clampedY = Math.max(0, Math.min(MAX_AIR_Y, rawY));
                setLocalBodies((prev) => ({
                  ...prev,
                  [pet.petId]: {
                    x: clampedX,
                    y: clampedY,
                    vx: meta.vx,
                    vy: meta.vy,
                    facing: Math.abs(meta.vx) > 8 ? (meta.vx >= 0 ? 1 : -1) : facing,
                    airborne: false,
                  },
                }));
              }}
              onPointerUp={(e) => finishPointerDrag(pet, e, false)}
              onPointerCancel={(e) => finishPointerDrag(pet, e, true)}
            >
              {packObj ? (
                <PetPackPlayer
                  client={client}
                  pack={packObj}
                  mood={pet.mood}
                  playing={anyActiveMotion && !stage.focusShield}
                  facing={facing}
                  sizeOverride={isPip ? undefined : 72}
                />
              ) : (
                <PetSvg
                  skin={petSkin}
                  mood={pet.mood}
                  size={isPip ? 84 : 70}
                  accentHex={pet.accentHex}
                  companionTag={pet.petId}
                  client={pet.client}
                  emote={pet.emote}
                  facing={facing}
                  accessories={petAccessories}
                />
              )}
              <span className="pet-actor-label">
                <span>{resolvePetDisplayName(pet)}</span>
                {typeof pet.quotaTier === "number" && pet.quotaLabel && (
                  <span
                    className={`pet-quota-badge tier-${pet.quotaTier}`}
                    data-testid={`pet-quota-tier-${pet.petId}`}
                  >
                    {pet.quotaLabel}
                  </span>
                )}
                {!obsMode && typeof pet.energy === "number" && (
                  <span className="pet-actor-energy">⚡{pet.energy}</span>
                )}
              </span>
            </div>
          </React.Fragment>
        );
      })}

      {/* Right-Click Interactive Context Menu (omitted in clean OBS Browser Source mode) */}
      {!obsMode && menuPet && contextMenu && (
        <div
          data-hit-id="pet-menu"
          className="pet-context-menu"
          style={{ left: contextMenu.x, top: contextMenu.y }}
          onPointerDown={(e) => e.stopPropagation()}
        >
          <div className="pet-menu-head">
            <span>{resolvePetDisplayName(menuPet)}</span>
            <span className="muted mono">
              ♥{menuPet.affection ?? 0} · ⚡{menuPet.energy ?? 85}
            </span>
          </div>
          <button
            type="button"
            className="pet-menu-btn"
            onClick={() => void runInteract(menuPet.petId, "pet")}
          >
            <span>{zh ? "抚摸摸头" : "Pet / Pat"}</span>
            <span>♥</span>
          </button>
          <button
            type="button"
            className="pet-menu-btn"
            onClick={() => void runInteract(menuPet.petId, "feed")}
          >
            <span>{zh ? "投喂能量零食" : "Feed Snack"}</span>
            <span>⚡+18</span>
          </button>
          {stage.pets.length >= 2 && (
            <button
              type="button"
              className="pet-menu-btn"
              onClick={() => void runInteract(menuPet.petId, "play")}
            >
              <span>{zh ? "和同伴一起玩" : "Play with Friends"}</span>
              <span>✈</span>
            </button>
          )}
          <button
            type="button"
            className="pet-menu-btn"
            onClick={() =>
              void runInteract(menuPet.petId, menuPet.sleepManual ? "wake" : "sleep")
            }
          >
            <span>
              {menuPet.sleepManual
                ? zh ? "唤醒" : "Wake Up"
                : zh ? "小憩一下" : "Take a Nap"}
            </span>
            <span>{menuPet.sleepManual ? "☀" : "Zzz"}</span>
          </button>
          {(menuPet.activeSessionId || menuPet.client !== "pip") && (
            <button
              type="button"
              className="pet-menu-btn"
              onClick={() => {
                setContextMenu(null);
                void sendStageMsg({
                  cmd: "jump_to_session",
                  sessionId: menuPet.activeSessionId || menuPet.petId,
                  client: menuPet.client,
                  projectPath: menuPet.activeProjectPath || "",
                });
              }}
            >
              <span>{zh ? "跳转到关联窗口" : "Jump to Window"}</span>
              <span>↗</span>
            </button>
          )}
          <button
            type="button"
            className="pet-menu-btn"
            onClick={() => {
              const targetPetId = menuPet.petId;
              setContextMenu(null);
              void toggleWindow("cockpit");
              if (client) {
                void client
                  .triggerVoiceWake({ petId: targetPetId, source: "pet-strip" })
                  .then((res) => {
                    if (res.stage) setStage(res.stage);
                  })
                  .catch(() => {});
              }
            }}
          >
            <span>{zh ? "唤醒语音对话" : "Voice Talk"}</span>
            <span>🎙</span>
          </button>
          <button
            type="button"
            className="pet-menu-btn"
            onClick={() => {
              setContextMenu(null);
              const obsUrl = `${window.location.origin}${window.location.pathname}${window.location.search}#/pet-obs`;
              void navigator.clipboard?.writeText(obsUrl);
            }}
          >
            <span>{zh ? "复制 OBS 透明源链接" : "Copy OBS Source URL"}</span>
            <span>📺</span>
          </button>
          <button
            type="button"
            className="pet-menu-btn"
            onClick={() => {
              setContextMenu(null);
              void toggleWindow("cockpit");
            }}
          >
            <span>{zh ? "打开桌宠与主控台" : "Open Pets & Deck"}</span>
              <span>⚙</span>
          </button>
          {menuPet.petId !== "pip" && (
            <button
              type="button"
              className="pet-menu-btn"
              style={{ color: "var(--bad)" }}
              onClick={() => void runInteract(menuPet.petId, "dismiss")}
            >
              <span>{zh ? "遣回同伴" : "Dismiss"}</span>
              <span>×</span>
            </button>
          )}
          <div className="pet-menu-emotes">
            {(["heart", "sparkle", "party", "music"] as const).map((em) => (
              <button
                key={em}
                type="button"
                className="pet-menu-emote-pill"
                onClick={() => void runEmote(menuPet.petId, em)}
              >
                {em === "heart" ? "♥" : em === "sparkle" ? "✦" : em === "party" ? "🎉" : "♪"}
              </button>
            ))}
          </div>
        </div>
      )}
    </div>
  );
};
