/**
 * @fileoverview Single-screen transparent multi-pet stage renderer + OBS Theater controller.
 * Renders:
 *   - HUD 4 modes (`bar` / `notch` / `orb` / `dock`)
 *   - Pip (`1.0x`) + up to 5 agent companions (`0.82x`) with `hostLabel` nameplates
 *   - Quadratic Bezier PaperPlane animation
 *   - Non-overlapping speech bubbles using engine-resolved `bubbleBox` coordinates
 *   - `{ cmd: "update_hit_rects", monitorId, rects }` over `window.ipc?.postMessage`
 *   - 0-fps idle RAF suspension via `createIdleAwareRafLoop`
 */

import { renderHudWidget } from "./hud.mjs";
import {
  decideApproval,
  fetchHudSnapshot,
  fetchStageState,
  getAuthToken,
  interactStage,
  openEventStream,
} from "./shared/api.mjs";
import { applyThemeToDocument, tClient } from "./shared/i18n-client.mjs";
import { applyPrivacyMask } from "./shared/privacy.mjs";
import { createIdleAwareRafLoop } from "./shared/stage-loop.mjs";

export function sampleBezierPoint(p0, p1, p2, t) {
  const tt = Math.max(0, Math.min(1, Number.isFinite(t) ? t : 0));
  const u = 1 - tt;
  const x = u * u * p0.x + 2 * u * tt * p1.x + tt * tt * p2.x;
  const y = u * u * p0.y + 2 * u * tt * p1.y + tt * tt * p2.y;
  const dx = 2 * u * (p1.x - p0.x) + 2 * tt * (p2.x - p1.x);
  const dy = 2 * u * (p1.y - p0.y) + 2 * tt * (p2.y - p1.y);
  const angleDeg =
    dx === 0 && dy === 0
      ? Math.atan2(p2.y - p0.y, p2.x - p0.x) * (180 / Math.PI)
      : Math.atan2(dy, dx) * (180 / Math.PI);
  return { x, y, angleDeg };
}

export function detectObsPrivacyForced(doc = globalThis.document, win = globalThis.window) {
  if (doc?.documentElement?.dataset?.obs === "1") return true;
  if (doc?.documentElement?.dataset?.privacyForced === "1") return true;
  const pathname = String(win?.location?.pathname ?? "");
  if (pathname.includes("/stage/obs") || pathname.includes("stage-obs.html")) {
    return true;
  }
  const qs = String(win?.location?.search ?? "");
  if (qs) {
    const params = new URLSearchParams(qs);
    if (params.get("privacy") === "1" || params.get("obs") === "1") {
      return true;
    }
  }
  return false;
}

export function computeStageHitRects({ stageState, hudElement, obsMode = false } = {}) {
  if (obsMode) return [];
  const rects = [];
  if (hudElement && typeof hudElement.getBoundingClientRect === "function") {
    const r = hudElement.getBoundingClientRect();
    if (r.width > 0 && r.height > 0) {
      rects.push({
        id: "hud-slot",
        x: Math.round(r.left),
        y: Math.round(r.top),
        w: Math.round(r.width),
        h: Math.round(r.height),
        interactive: true,
      });
    }
  }
  if (Array.isArray(stageState?.hitRects)) {
    for (const hr of stageState.hitRects) {
      if (hr && typeof hr.x === "number" && typeof hr.y === "number") {
        rects.push({
          id: String(hr.id || "rect"),
          x: Math.round(hr.x),
          y: Math.round(hr.y),
          w: Math.round(hr.w),
          h: Math.round(hr.h),
          interactive: hr.interactive !== false,
        });
      }
    }
  }
  return rects;
}

function postRustIpc(payload) {
  try {
    globalThis.window?.ipc?.postMessage?.(JSON.stringify(payload));
  } catch {
    /* ignore outside native WebView2 host */
  }
}

function buildMagpieRigSvg(pet, lowLumaContrast = false) {
  const accent = pet.color || "#22d3ee";
  const strokeGlow = lowLumaContrast ? "#f8fafc" : "#0f172a";
  const isSleeping = pet.state === "Sleeping";
  const isAlert = pet.state === "NeedsYouAlert";
  const isShield = pet.state === "FocusShieldQuiet";
  const opacity = isShield ? "0.62" : "1";

  return `<svg class="pet-svg" viewBox="0 0 84 84" width="${pet.sizePx}" height="${pet.sizePx}" style="opacity:${opacity}" aria-hidden="true">
    <ellipse cx="42" cy="76" rx="22" ry="5" fill="rgba(2,6,23,0.34)"/>
    <g class="pet-body">
      <path d="M22 48 C18 30, 32 16, 46 18 C59 20, 66 34, 62 50 C59 62, 46 68, 34 66 C26 64, 23 56, 22 48 Z"
            fill="#0f172a" stroke="${strokeGlow}" stroke-width="2"/>
      <path d="M31 44 C34 34, 48 34, 52 45 C54 55, 45 62, 36 60 C31 58, 29 50, 31 44 Z"
            fill="#f8fafc"/>
      <path d="M18 42 L8 52 L22 54 Z" fill="${accent}"/>
      <path d="M52 34 C60 36, 67 45, 62 53 C56 50, 52 44, 52 34 Z" fill="${accent}" opacity="0.9"/>
      <polygon points="59,25 71,28 59,32" fill="#f59e0b"/>
      ${
        isSleeping
          ? `<path d="M46 25 Q50 28 54 25" fill="none" stroke="#f8fafc" stroke-width="2" stroke-linecap="round"/>`
          : `<circle cx="50" cy="25" r="3" fill="#ffffff"/><circle cx="51" cy="25" r="1.4" fill="#020617"/>`
      }
      ${
        isAlert
          ? `<circle cx="62" cy="14" r="7" fill="#f59e0b"/><text x="62" y="18" text-anchor="middle" fill="#0f172a" font-size="11" font-weight="800">!</text>`
          : ""
      }
    </g>
  </svg>`;
}

export function startStageController({
  monitorId = "primary",
  doc = globalThis.document,
  win = globalThis.window,
} = {}) {
  if (!doc || !win) return null;
  const obsMode = detectObsPrivacyForced(doc, win);
  const hudSlot = doc.getElementById("hud-slot");
  const petsLayer = doc.getElementById("pets-layer");
  const bubblesLayer = doc.getElementById("bubbles-layer");
  const planesLayer = doc.getElementById("planes-layer");
  const statusPill = doc.getElementById("stage-status-pill");

  let latestHud = null;
  let latestStage = null;
  let pointerDragActive = false;
  let lowLumaContrast = false;
  let lastHitRectJson = "";

  const isAnimationActive = () => {
    if (pointerDragActive) return true;
    const planes = latestStage?.paperPlanes?.length ?? 0;
    const animCount = latestStage?.activeAnimationCount ?? 0;
    return planes > 0 || animCount > 0;
  };

  function emitHitRects() {
    const rects = computeStageHitRects({
      stageState: latestStage,
      hudElement: hudSlot?.firstElementChild ?? hudSlot,
      obsMode,
    });
    const serialized = JSON.stringify(rects);
    if (serialized !== lastHitRectJson) {
      lastHitRectJson = serialized;
      postRustIpc({ cmd: "update_hit_rects", monitorId, rects });
    }
  }

  function renderPlanes(nowMs) {
    if (!planesLayer) return;
    const planes = Array.isArray(latestStage?.paperPlanes)
      ? latestStage.paperPlanes
      : [];
    if (planes.length === 0) {
      if (planesLayer.childElementCount > 0) planesLayer.replaceChildren();
      return;
    }

    const stageW = Math.max(320, latestStage?.layout?.stageWidth || win.innerWidth || 1280);
    const stageH = Math.max(200, latestStage?.layout?.stageHeight || win.innerHeight || 720);
    const scaleX = (win.innerWidth || stageW) / stageW;
    const scaleY = (win.innerHeight || stageH) / stageH;

    const nodes = planes.map((plane) => {
      const elapsed = nowMs - (plane.startedAt ?? nowMs);
      const progress =
        typeof plane.durationMs === "number" && plane.durationMs > 0
          ? Math.max(0, Math.min(1, elapsed / plane.durationMs))
          : plane.progress ?? 0.5;
      const pt =
        plane.p0 && plane.p1 && plane.p2
          ? sampleBezierPoint(plane.p0, plane.p1, plane.p2, progress)
          : { x: plane.x ?? 300, y: plane.y ?? 200, angleDeg: plane.angleDeg ?? 0 };

      const wrap = doc.createElement("div");
      wrap.className = "paper-plane-node";
      wrap.style.left = `${(pt.x * scaleX).toFixed(1)}px`;
      wrap.style.top = `${(pt.y * scaleY).toFixed(1)}px`;
      wrap.style.transform = `translate(-50%, -50%) rotate(${pt.angleDeg.toFixed(1)}deg)`;
      wrap.innerHTML = `<svg viewBox="0 0 32 32" width="28" height="28" aria-hidden="true">
        <polygon points="2,16 30,6 20,26 14,18" fill="${plane.color || "#38bdf8"}" stroke="#f8fafc" stroke-width="1.4"/>
      </svg>`;
      return wrap;
    });

    planesLayer.replaceChildren(...nodes);
  }

  function renderStageDom() {
    const effectivePrivacy = obsMode || Boolean(latestHud?.privacyMode || latestStage?.privacyMode);
    const locale = latestHud?.locale ?? latestStage?.locale ?? "en";

    if (latestHud && hudSlot) {
      applyThemeToDocument(latestHud.settings?.theme ?? "auto", doc);
      renderHudWidget(hudSlot, latestHud, {
        locale,
        privacyMode: effectivePrivacy,
        readOnly: obsMode,
        onModeChange: async (hudMode) => {
          await interactStage({ action: "settings", settings: { hudMode } });
          await refreshAll();
        },
        onPatPip: async () => {
          await interactStage({ action: "pat", petId: "pip" });
          await refreshAll();
        },
        onDecideApproval: async (ask, action) => {
          await decideApproval(ask.askId, {
            fenceToken: ask.fenceToken,
            action,
            bySurface: "desktop-pet",
            actorId: "stage-user",
          });
          await refreshAll();
        },
      });
    }

    if (petsLayer && latestStage) {
      const stageW = Math.max(320, latestStage?.layout?.stageWidth || win.innerWidth || 1280);
      const stageH = Math.max(200, latestStage?.layout?.stageHeight || win.innerHeight || 720);
      const scaleX = (win.innerWidth || stageW) / stageW;
      const scaleY = (win.innerHeight || stageH) / stageH;

      const petNodes = (latestStage.pets ?? []).map((pet) => {
        const node = doc.createElement("div");
        node.className = `stage-pet state-${pet.state || "IdleRoam"} ${pet.isMain ? "is-main" : "is-companion"}`;
        node.dataset.petId = pet.id;
        node.style.left = `${((pet.centerX ?? 200) * scaleX - pet.sizePx / 2).toFixed(1)}px`;
        node.style.top = `${((pet.y ?? stageH - 100) * scaleY).toFixed(1)}px`;
        node.style.width = `${pet.sizePx}px`;

        const sprite = doc.createElement("div");
        sprite.className = "pet-sprite";
        sprite.innerHTML = buildMagpieRigSvg(pet, lowLumaContrast);

        const plate = doc.createElement("div");
        plate.className = "pet-nameplate";
        plate.textContent = pet.hostLabel ? `${pet.name} · ${pet.hostLabel}` : pet.name;

        node.append(sprite, plate);

        if (!obsMode) {
          node.addEventListener("click", async () => {
            await interactStage({ action: "pat", petId: pet.id });
            await refreshAll();
          });
          if (!pet.isMain && pet.sessionId) {
            node.addEventListener("dblclick", () => {
              postRustIpc({
                cmd: "jump_to_session",
                sessionId: pet.sessionId,
                client: pet.client || "agent",
                projectPath: effectivePrivacy ? "~/proj/***" : (pet.projectPath || ""),
              });
            });
          }
        }
        return node;
      });
      petsLayer.replaceChildren(...petNodes);
    }

    if (bubblesLayer && latestStage) {
      const stageW = Math.max(320, latestStage?.layout?.stageWidth || win.innerWidth || 1280);
      const stageH = Math.max(200, latestStage?.layout?.stageHeight || win.innerHeight || 720);
      const scaleX = (win.innerWidth || stageW) / stageW;
      const scaleY = (win.innerHeight || stageH) / stageH;

      const boxes = latestStage.layout?.bubbles ?? [];
      const bubbleNodes = boxes.map((box) => {
        const b = doc.createElement("div");
        b.className = `stage-bubble kind-${box.kind || "speech"}`;
        b.style.left = `${(box.x * scaleX).toFixed(1)}px`;
        b.style.top = `${(box.y * scaleY).toFixed(1)}px`;
        b.style.width = `${box.w}px`;
        b.textContent = box.text;
        return b;
      });
      bubblesLayer.replaceChildren(...bubbleNodes);
    }

    renderPlanes(Date.now());
    emitHitRects();
  }

  const rafLoop = createIdleAwareRafLoop({
    isActive: isAnimationActive,
    onFrame: ({ now }) => {
      renderPlanes(now);
      return isAnimationActive();
    },
    onStateChange: (stats) => {
      if (statusPill) {
        const loc = latestHud?.locale ?? "en";
        statusPill.hidden = obsMode;
        statusPill.textContent =
          stats.fpsMode === "active"
            ? tClient(loc, "stage.activeAnimating")
            : tClient(loc, "stage.idlePaused");
      }
    },
  });

  async function refreshAll() {
    const privacy = obsMode;
    try {
      const [hudRes, stageRes] = await Promise.all([
        fetchHudSnapshot({ privacy }),
        fetchStageState({ privacy }),
      ]);
      const rawHud = hudRes?.snapshot ?? hudRes;
      const rawStage = stageRes?.stage ?? stageRes;
      latestHud = obsMode ? applyPrivacyMask(rawHud, true) : rawHud;
      latestStage = obsMode ? applyPrivacyMask(rawStage, true) : rawStage;
      renderStageDom();
      rafLoop.wake();
    } catch {
      /* ignore transient fetch errors while daemon reconnects */
    }
  }

  win.addEventListener("pointerdown", () => {
    pointerDragActive = true;
    rafLoop.wake();
  });
  win.addEventListener("pointerup", () => {
    pointerDragActive = false;
  });
  win.addEventListener("resize", () => renderStageDom());

  win.addEventListener("magpie-rust-evt", (ev) => {
    const msg = ev?.detail;
    if (!msg || typeof msg !== "object") return;
    if (msg.evt === "foreground_screen_luma") {
      lowLumaContrast = Number(msg.avgLuma) < 0.35;
      renderStageDom();
    } else if (msg.evt === "focus_shield_state") {
      interactStage({
        action: "focusShield",
        active: Boolean(msg.active),
        reason: msg.reason || "none",
      }).then(refreshAll);
    }
  });

  const token = getAuthToken({ win });
  const es = openEventStream(
    {
      "stage.updated": (payload) => {
        latestStage = obsMode ? applyPrivacyMask(payload, true) : payload;
        renderStageDom();
        rafLoop.wake();
      },
      "hud.updated": (payload) => {
        latestHud = obsMode ? applyPrivacyMask(payload, true) : payload;
        renderStageDom();
        rafLoop.wake();
      },
      "ask.created": () => refreshAll(),
      "ask.resolved": () => refreshAll(),
      "session.updated": () => refreshAll(),
      "message.sent": () => refreshAll(),
    },
    { token },
  );

  postRustIpc({ cmd: "stage_ready", monitorId });
  refreshAll();

  return Object.freeze({
    rafLoop,
    refreshAll,
    destroy: () => {
      es?.close?.();
      rafLoop.dispose();
    },
  });
}

if (typeof globalThis.window !== "undefined" && typeof globalThis.document !== "undefined") {
  if (globalThis.document.getElementById("stage-root")) {
    startStageController();
  }
}
