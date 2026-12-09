import React, { useCallback, useEffect, useRef, useState } from "react";
import type { InstalledPetPack, PaperPlaneFlight, PetStageState } from "../lib/apiTypes";
import { DeckClient } from "../lib/client";
import {
  onTauriStageEvent,
  resolveDaemonConnection,
  sendStageMsg,
} from "../lib/tauriBridge";
import { PetSvg } from "../stage/PetSvg";

interface ActivePlanePos {
  id: string;
  x: number;
  y: number;
  summary: string;
}

export const PetStripView: React.FC = () => {
  const [stage, setStage] = useState<PetStageState>({
    focusShield: false,
    pets: [
      {
        petId: "pip",
        client: "pip",
        displayName: "小鹊 · Pip",
        accentHex: "#34d399",
        mood: "idle",
        x: 480,
        y: 0,
        vx: 0,
        bubbleX: 480,
        bubbleUntil: 0,
        lastSayAt: 0,
      },
    ],
    activePlanes: [],
  });
  const [skin, setSkin] = useState("cyber");
  const [packWebmUrl, setPackWebmUrl] = useState<string | null>(null);
  const [draggingId, setDraggingId] = useState<string | null>(null);
  const [dragOverrides, setDragOverrides] = useState<Record<string, number>>({});
  const [planePositions, setPlanePositions] = useState<ActivePlanePos[]>([]);
  const rootRef = useRef<HTMLDivElement | null>(null);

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

  useEffect(() => {
    void sendStageMsg({
      cmd: "stage_ready",
      monitorId: "primary",
      windowRole: "pet-strip",
    });

    let alive = true;
    let stopSse: (() => void) | null = null;
    let unlistenStage: (() => void) | null = null;

    const loadInitial = async (dc: DeckClient) => {
      try {
        const snap = await dc.getSnapshot("24h");
        if (!alive) return;
        if (snap.pets) setStage(snap.pets);
        const curSkin = snap.settings.pet.skin || "cyber";
        setSkin(curSkin);
        if (curSkin.startsWith("pack:")) {
          const packId = curSkin.slice(5);
          const packsRes = await dc.listPetPacks();
          const found: InstalledPetPack | undefined = packsRes.packs.find(
            (p) => p.manifest.id === packId
          );
          if (found?.primaryWebm) {
            const assetRes = await fetch(
              `${dc.baseUrl}/api/pets/packs/${encodeURIComponent(packId)}/asset/${found.primaryWebm}`,
              { headers: { Authorization: `Bearer ${dc.token}` } }
            );
            if (assetRes.ok) {
              const blob = await assetRes.blob();
              setPackWebmUrl((prev) => {
                if (prev?.startsWith("blob:")) URL.revokeObjectURL(prev);
                return URL.createObjectURL(blob);
              });
            }
          } else {
            setPackWebmUrl((prev) => {
              if (prev?.startsWith("blob:")) URL.revokeObjectURL(prev);
              return null;
            });
          }
        } else {
          setPackWebmUrl(null);
        }
        document.documentElement.dataset.theme =
          snap.settings.theme === "light" ? "light" : "dark";
      } catch {
        // fallback stays
      }
    };

    const boot = async () => {
      unlistenStage = await onTauriStageEvent((msg) => {
        if (!alive) return;
        if (msg.evt === "focus_shield_state") {
          setStage((prev) => ({ ...prev, focusShield: msg.active }));
        }
      });

      const conn = await resolveDaemonConnection();
      if (!alive || !conn) return;
      const dc = new DeckClient(conn.baseUrl, conn.token);
      await loadInitial(dc);
      stopSse = dc.connectEvents({
        onEvent: (evt) => {
          if (!alive) return;
          if (evt === "pets" || evt === "settings" || evt === "asks") {
            void loadInitial(dc);
          }
        },
      });
    };

    void boot();
    return () => {
      alive = false;
      stopSse?.();
      unlistenStage?.();
    };
  }, []);

  // Strict 0-FPS idle stop: rAF only runs when paper planes are flying or dragging
  useEffect(() => {
    const planes: PaperPlaneFlight[] = stage.activePlanes ?? [];
    const needsRaf = planes.length > 0 || draggingId !== null;
    window.__magpiePetStageRafRunning = needsRaf;
    if (!needsRaf) {
      setPlanePositions([]);
      return;
    }

    let rafId = 0;
    const step = () => {
      const now = Date.now();
      const next: ActivePlanePos[] = [];
      for (const p of planes) {
        const elapsed = Math.max(0, now - p.startedAt);
        const dur = Math.max(1, p.durationMs);
        if (elapsed <= dur) {
          const u = elapsed / dur;
          const fromPet = stage.pets.find((a) => a.petId === p.fromPet) ?? stage.pets[0];
          const toPet = stage.pets.find((a) => a.client === p.toPet || a.petId === p.toPet) ?? stage.pets[stage.pets.length - 1];
          const x0 = fromPet?.x ?? 240;
          const x2 = toPet?.x ?? 680;
          const cx = (x0 + x2) * 0.5;
          const y0 = 115;
          const cy = 22;
          const inv = 1 - u;
          const x = inv * inv * x0 + 2 * inv * u * cx + u * u * x2;
          const y = inv * inv * y0 + 2 * inv * u * cy + u * u * y0;
          next.push({ id: p.id, x, y, summary: p.summary });
        }
      }
      setPlanePositions(next);
      if (next.length > 0 || draggingId !== null) {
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
  }, [stage.activePlanes, stage.pets, draggingId]);

  useEffect(() => {
    reportHitRects();
  }, [stage, dragOverrides, reportHitRects]);

  const anyActiveMotion =
    stage.activePlanes.length > 0 ||
    draggingId !== null ||
    stage.pets.some((p) => p.mood === "working" || p.mood === "waiting");

  return (
    <div
      ref={rootRef}
      className={`pet-strip-root ${stage.focusShield ? "focus-shield" : ""} ${
        anyActiveMotion ? "" : "stage-idle"
      }`}
    >
      <div className="paper-plane-layer">
        {planePositions.map((pl) => (
          <div key={pl.id} className="paper-plane-node" style={{ left: pl.x, top: pl.y }}>
            <span>✈</span>
            <span>{pl.summary.slice(0, 22)}</span>
          </div>
        ))}
      </div>

      {stage.pets.map((pet) => {
        const isPip = pet.petId === "pip";
        const px = dragOverrides[pet.petId] ?? pet.x;
        return (
          <React.Fragment key={pet.petId}>
            {pet.bubble && (
              <div
                data-hit-id={`bubble-${pet.petId}`}
                className="pet-bubble"
                style={{ left: pet.bubbleX || px }}
              >
                {pet.bubble}
              </div>
            )}
            <div
              data-hit-id={`pet-${pet.petId}`}
              className={`pet-actor ${draggingId === pet.petId ? "dragging" : ""}`}
              style={{ left: px }}
              onPointerDown={(e) => {
                setDraggingId(pet.petId);
                (e.currentTarget as HTMLElement).setPointerCapture(e.pointerId);
                void sendStageMsg({
                  cmd: "resize_pet_strip",
                  monitorId: "primary",
                  heightPx: 320,
                  expandedForDrag: true,
                });
              }}
              onPointerMove={(e) => {
                if (draggingId !== pet.petId) return;
                const w = rootRef.current?.clientWidth || 960;
                const clamped = Math.max(48, Math.min(w - 48, e.clientX));
                setDragOverrides((prev) => ({ ...prev, [pet.petId]: clamped }));
              }}
              onPointerUp={() => {
                if (draggingId !== pet.petId) return;
                setDraggingId(null);
                void sendStageMsg({
                  cmd: "resize_pet_strip",
                  monitorId: "primary",
                  heightPx: 180,
                  expandedForDrag: false,
                });
              }}
            >
              {isPip && packWebmUrl ? (
                <video
                  src={packWebmUrl}
                  width={84}
                  height={84}
                  muted
                  loop={anyActiveMotion && !stage.focusShield}
                  autoPlay={anyActiveMotion && !stage.focusShield}
                  playsInline
                  style={{ display: "block", pointerEvents: "none" }}
                />
              ) : (
                <PetSvg
                  skin={skin}
                  mood={pet.mood}
                  size={isPip ? 84 : 68}
                  accentHex={pet.accentHex}
                  companionTag={pet.petId}
                />
              )}
              <span className="pet-actor-label">{pet.displayName}</span>
            </div>
          </React.Fragment>
        );
      })}
    </div>
  );
};
