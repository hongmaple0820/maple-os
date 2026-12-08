/**
 * @fileoverview PetStageEngine orchestrating 1 main steward (Pip / 小鹊, 1.0x)
 * and up to 5 active agent companions (0.82x), 8-state lifecycle, PaperPlane
 * Bezier flight, Focus Shield, Sleeping, and zero-overlap layout snapshots.
 */

import { normalizeLocale, t } from "@magpie-deck/i18n";
import { DEFAULT_PIP_PETPACK } from "./pet-pack.mjs";
import {
  COMPANION_PET_SCALE,
  MAIN_PET_SCALE,
  countBubbleCollisions,
  getPetSizePx,
  resolveStageLayout,
  sampleQuadraticBezier,
} from "./physics.mjs";
import {
  DEFAULT_SOCIAL_COOLDOWN_MS,
  DialogueDirector,
} from "./dialogue-director.mjs";

export const PET_STAGE_STATES = Object.freeze({
  IdleRoam: "IdleRoam",
  WorkingTool: "WorkingTool",
  CollaboratingPaperPlane: "CollaboratingPaperPlane",
  NeedsYouAlert: "NeedsYouAlert",
  HappyCelebrate: "HappyCelebrate",
  SocialEncounter: "SocialEncounter",
  FocusShieldQuiet: "FocusShieldQuiet",
  Sleeping: "Sleeping",
});

export const MAX_COMPANION_PETS = 5;
export const HAPPY_CELEBRATE_DURATION_MS = 2500;
export const PAPER_PLANE_FLIGHT_DURATION_MS = 1400;
export const PAPER_PLANE_BUBBLE_DURATION_MS = 3200;
export const TOOL_BUBBLE_DURATION_MS = 3600;
export const SOCIAL_ENCOUNTER_DURATION_MS = 3600;
export const SLEEP_INACTIVITY_MS = 15 * 60 * 1000;
export const SOCIAL_TRIGGER_DISTANCE_PX = 64;

const PHASE_PRIORITY = Object.freeze({
  waiting: 3,
  running: 2,
  idle: 1,
});

const CLIENT_META = Object.freeze({
  claude: { en: "Crimson Feather", zh: "赤羽", color: "#F97316" },
  "claude-code": { en: "Crimson Feather", zh: "赤羽", color: "#F97316" },
  codex: { en: "Azure Feather", zh: "蓝羽", color: "#38BDF8" },
  dsh: { en: "Ink Feather", zh: "墨羽", color: "#A78BFA" },
  antigravity: { en: "Star Feather", zh: "星羽", color: "#FACC15" },
  opencode: { en: "Jade Feather", zh: "翠羽", color: "#10B981" },
  gemini: { en: "Sky Feather", zh: "天羽", color: "#60A5FA" },
  qwen: { en: "Coral Feather", zh: "珊瑚羽", color: "#EC4899" },
  mimocode: { en: "Mint Feather", zh: "薄荷羽", color: "#34D399" },
});

function resolveCompanionIdentity(client) {
  const key = String(client ?? "agent").trim().toLowerCase();
  const hit = CLIENT_META[key];
  if (hit) return hit;
  const label = String(client ?? "Agent").trim() || "Agent";
  return { en: label, zh: label, color: "#94A3B8" };
}

function defaultPetAnimForState(state) {
  switch (state) {
    case PET_STAGE_STATES.WorkingTool:
      return "type-fast";
    case PET_STAGE_STATES.CollaboratingPaperPlane:
      return "fold-paper-plane";
    case PET_STAGE_STATES.NeedsYouAlert:
      return "jump-alert";
    case PET_STAGE_STATES.HappyCelebrate:
      return "spin-cheer";
    case PET_STAGE_STATES.SocialEncounter:
      return "wave-wing";
    case PET_STAGE_STATES.FocusShieldQuiet:
      return "breath";
    case PET_STAGE_STATES.Sleeping:
      return "curl-nap";
    case PET_STAGE_STATES.IdleRoam:
    default:
      return "breath";
  }
}

/**
 * Multi-pet stage choreography engine.
 */
export class PetStageEngine {
  #locale;
  #hostLabel;
  #stageWidth;
  #stageHeight;
  #director;
  #petPack;
  #sleepInactivityMs;

  #pip;
  #companions = new Map(); // sessionId -> pet internal record
  #paperPlanes = [];
  #planeSeq = 1;
  #focusShield = { active: false, reason: "none", updatedAt: 0 };
  #lastActivityAt;
  #lastTickAt;
  #quotaPct = 62;

  /**
   * @param {{
   *   locale?: string,
   *   hostLabel?: string,
   *   stageWidth?: number,
   *   stageHeight?: number,
   *   petPack?: object,
   *   socialCooldownMs?: number,
   *   sleepInactivityMs?: number,
   *   now?: number,
   * }} [options]
   */
  constructor({
    locale = "en",
    hostLabel = "local",
    stageWidth = 1280,
    stageHeight = 720,
    petPack = DEFAULT_PIP_PETPACK,
    socialCooldownMs = DEFAULT_SOCIAL_COOLDOWN_MS,
    sleepInactivityMs = SLEEP_INACTIVITY_MS,
    now = Date.now(),
  } = {}) {
    this.#locale = normalizeLocale(locale);
    this.#hostLabel = String(hostLabel || "local");
    this.#stageWidth = stageWidth;
    this.#stageHeight = stageHeight;
    this.#petPack = petPack;
    this.#sleepInactivityMs = sleepInactivityMs;
    this.#director = new DialogueDirector({
      locale: this.#locale,
      socialCooldownMs,
    });
    this.#lastActivityAt = now;
    this.#lastTickAt = now;

    this.#pip = {
      id: "pip",
      isMain: true,
      scale: MAIN_PET_SCALE,
      sizePx: getPetSizePx(MAIN_PET_SCALE),
      hostLabel: this.#hostLabel,
      client: "magpie-deck",
      sessionId: null,
      environmentId: "local",
      color: "#22D3EE",
      phase: "idle",
      baseState: PET_STAGE_STATES.IdleRoam,
      state: PET_STAGE_STATES.IdleRoam,
      anim: "breath",
      bubble: null,
      x: Math.round(stageWidth * 0.5),
      pendingAskIds: new Set(),
      celebrateUntil: 0,
      collabUntil: 0,
      socialUntil: 0,
    };
  }

  get director() {
    return this.#director;
  }

  get petPack() {
    return this.#petPack;
  }

  setLocale(locale) {
    this.#locale = normalizeLocale(locale);
    this.#director.setLocale(this.#locale);
    return this.#locale;
  }

  setStageBounds({ stageWidth, stageHeight } = {}) {
    if (typeof stageWidth === "number" && Number.isFinite(stageWidth) && stageWidth >= 320) {
      this.#stageWidth = stageWidth;
    }
    if (typeof stageHeight === "number" && Number.isFinite(stageHeight) && stageHeight >= 200) {
      this.#stageHeight = stageHeight;
    }
  }

  setQuotaHint(quotaPct) {
    if (typeof quotaPct === "number" && Number.isFinite(quotaPct)) {
      this.#quotaPct = Math.max(0, Math.min(100, Math.round(quotaPct)));
    }
  }

  #getAllPetsRaw() {
    return [this.#pip, ...this.#companions.values()];
  }

  #findPetById(petId) {
    if (petId === "pip") return this.#pip;
    for (const pet of this.#companions.values()) {
      if (pet.id === petId) return pet;
    }
    return null;
  }

  #findPetForEvent({ sessionId, client } = {}) {
    if (sessionId && this.#companions.has(sessionId)) {
      return this.#companions.get(sessionId);
    }
    if (client) {
      const targetClient = String(client).trim().toLowerCase();
      for (const pet of this.#companions.values()) {
        if (String(pet.client).toLowerCase() === targetClient) {
          return pet;
        }
      }
    }
    return null;
  }

  #computeEffectiveState(pet, now) {
    if (this.#focusShield.active) {
      return PET_STAGE_STATES.FocusShieldQuiet;
    }
    if (pet.collabUntil > now) {
      return PET_STAGE_STATES.CollaboratingPaperPlane;
    }
    if (pet.pendingAskIds.size > 0 || pet.phase === "waiting") {
      return PET_STAGE_STATES.NeedsYouAlert;
    }
    if (pet.celebrateUntil > now) {
      return PET_STAGE_STATES.HappyCelebrate;
    }
    if (pet.socialUntil > now) {
      return PET_STAGE_STATES.SocialEncounter;
    }
    if (pet.baseState === PET_STAGE_STATES.WorkingTool || pet.phase === "running") {
      return PET_STAGE_STATES.WorkingTool;
    }
    if (pet.baseState === PET_STAGE_STATES.Sleeping) {
      return PET_STAGE_STATES.Sleeping;
    }
    return PET_STAGE_STATES.IdleRoam;
  }

  #refreshStates(now) {
    const companions = [...this.#companions.values()];
    const anyWaiting = companions.some(
      (c) => c.pendingAskIds.size > 0 || c.phase === "waiting",
    );
    const anyRunning = companions.some((c) => c.phase === "running");

    if (this.#pip.pendingAskIds.size > 0 || (anyWaiting && companions.length === 0)) {
      this.#pip.phase = "waiting";
      this.#pip.baseState = PET_STAGE_STATES.NeedsYouAlert;
    } else if (anyWaiting) {
      this.#pip.phase = "waiting";
      this.#pip.baseState = PET_STAGE_STATES.NeedsYouAlert;
    } else if (anyRunning) {
      this.#pip.phase = "running";
      this.#pip.baseState = PET_STAGE_STATES.WorkingTool;
    } else {
      this.#pip.phase = "idle";
      if (this.#pip.baseState !== PET_STAGE_STATES.Sleeping) {
        this.#pip.baseState = PET_STAGE_STATES.IdleRoam;
      }
    }

    for (const pet of this.#getAllPetsRaw()) {
      if (pet.bubble && pet.bubble.expiresAt <= now) {
        pet.bubble = null;
      }
      const nextState = this.#computeEffectiveState(pet, now);
      if (pet.state !== nextState) {
        pet.state = nextState;
        if (
          nextState !== PET_STAGE_STATES.SocialEncounter &&
          nextState !== PET_STAGE_STATES.WorkingTool
        ) {
          pet.anim = defaultPetAnimForState(nextState);
        }
      }
      if (this.#focusShield.active) {
        pet.bubble = null;
        pet.anim = "breath";
      }
    }
  }

  /**
   * Synchronize up to 5 companion pets bound to active sessions
   * prioritized `waiting > running > idle`.
   *
   * @param {Array<object>} sessions
   * @param {number} [now=Date.now()]
   */
  syncSessions(sessions = [], now = Date.now()) {
    const eligible = (Array.isArray(sessions) ? sessions : [])
      .filter(
        (s) =>
          s &&
          typeof s.id === "string" &&
          s.id.length > 0 &&
          (s.phase === "waiting" || s.phase === "running" || s.phase === "idle"),
      )
      .sort((a, b) => {
        const pa = PHASE_PRIORITY[a.phase] ?? 0;
        const pb = PHASE_PRIORITY[b.phase] ?? 0;
        if (pb !== pa) return pb - pa;
        const oa = Number(a.source?.observedAt ?? 0);
        const ob = Number(b.source?.observedAt ?? 0);
        if (ob !== oa) return ob - oa;
        return a.id.localeCompare(b.id);
      })
      .slice(0, MAX_COMPANION_PETS);

    const nextMap = new Map();
    let hasActiveWork = false;

    for (const s of eligible) {
      if (s.phase === "waiting" || s.phase === "running") {
        hasActiveWork = true;
      }
      const existing = this.#companions.get(s.id);
      const identity = resolveCompanionIdentity(s.client);
      const baseState =
        s.phase === "waiting"
          ? PET_STAGE_STATES.NeedsYouAlert
          : s.phase === "running"
            ? PET_STAGE_STATES.WorkingTool
            : PET_STAGE_STATES.IdleRoam;

      if (existing) {
        existing.hostLabel = s.hostLabel || s.environmentId || this.#hostLabel;
        existing.client = s.client || existing.client;
        existing.environmentId = s.environmentId || existing.environmentId;
        existing.phase = s.phase;
        existing.baseState = baseState;
        existing.color = identity.color;
        existing.nameDef = identity;
        if (s.phase === "waiting" && !existing.bubble && !this.#focusShield.active) {
          const waitDialog = this.#director.mapToolToDialogue({
            toolName: "approval",
            status: "waiting",
            locale: this.#locale,
          });
          existing.bubble = {
            text: waitDialog.text,
            kind: "waiting",
            expiresAt: now + TOOL_BUBBLE_DURATION_MS,
          };
        }
        nextMap.set(s.id, existing);
      } else {
        nextMap.set(s.id, {
          id: `pet:${s.id}`,
          isMain: false,
          nameDef: identity,
          scale: COMPANION_PET_SCALE,
          sizePx: getPetSizePx(COMPANION_PET_SCALE),
          hostLabel: s.hostLabel || s.environmentId || this.#hostLabel,
          client: s.client || "agent",
          sessionId: s.id,
          environmentId: s.environmentId || "local",
          color: identity.color,
          phase: s.phase,
          baseState,
          state: baseState,
          anim: defaultPetAnimForState(baseState),
          bubble:
            s.phase === "waiting" && !this.#focusShield.active
              ? {
                  text: this.#director.mapToolToDialogue({
                    toolName: "approval",
                    status: "waiting",
                    locale: this.#locale,
                  }).text,
                  kind: "waiting",
                  expiresAt: now + TOOL_BUBBLE_DURATION_MS,
                }
              : null,
          x: undefined,
          pendingAskIds: new Set(),
          celebrateUntil: 0,
          collabUntil: 0,
          socialUntil: 0,
        });
      }
    }

    this.#companions = nextMap;
    if (hasActiveWork) {
      this.#lastActivityAt = now;
      if (this.#pip.baseState === PET_STAGE_STATES.Sleeping) {
        this.#pip.baseState = PET_STAGE_STATES.IdleRoam;
      }
    }
    this.#refreshStates(now);
    return this.getSnapshot(now);
  }

  /**
   * Handle a tool execution event and translate it via zero-LLM DialogueDirector.
   */
  onToolEvent(evt = {}, now = Date.now()) {
    this.#lastActivityAt = now;
    const pet = this.#findPetForEvent(evt) ?? this.#pip;
    const dialogue = this.#director.mapToolToDialogue({
      toolName: evt.toolName,
      riskLevel: evt.riskLevel,
      status: evt.status,
      locale: this.#locale,
    });

    if (dialogue.mood === "waiting") {
      pet.baseState = PET_STAGE_STATES.NeedsYouAlert;
    } else {
      pet.baseState = PET_STAGE_STATES.WorkingTool;
    }
    pet.anim = dialogue.anim;

    if (!this.#focusShield.active) {
      pet.bubble = {
        text: dialogue.text,
        kind: dialogue.mood,
        expiresAt: now + TOOL_BUBBLE_DURATION_MS,
      };
    }

    this.#refreshStates(now);
    return dialogue;
  }

  /**
   * Trigger a sanitized PaperPlane Bezier flight on cross-session `send_message`.
   */
  onSendMessage(evt = {}, now = Date.now()) {
    this.#lastActivityAt = now;
    const sender =
      this.#findPetForEvent({
        sessionId: evt.fromSessionId ?? evt.from,
        client: evt.fromClient,
      }) ?? this.#pip;

    let receiver = this.#findPetForEvent({
      sessionId: evt.toSessionId ?? evt.to,
      client: evt.toClient,
    });
    if (!receiver || receiver.id === sender.id) {
      for (const comp of this.#companions.values()) {
        if (comp.id !== sender.id) {
          receiver = comp;
          break;
        }
      }
    }
    if (!receiver) {
      receiver = this.#pip;
    }

    const dialogue = this.#director.formatPaperPlaneDialogue({
      fromClient: evt.fromClient ?? sender.client,
      fromHostLabel: evt.fromHostLabel ?? sender.hostLabel,
      toClient: evt.toClient ?? evt.to ?? receiver.client,
      toHostLabel: evt.toHostLabel ?? receiver.hostLabel,
      kind: evt.kind ?? "handoff",
      locale: this.#locale,
    });

    const layout = resolveStageLayout({
      pets: this.#buildLayoutInputs(),
      stageWidth: this.#stageWidth,
      stageHeight: this.#stageHeight,
    });
    const senderPos = layout.pets.find((p) => p.id === sender.id) ?? layout.pets[0];
    const receiverPos =
      layout.pets.find((p) => p.id === receiver.id) ??
      layout.pets[layout.pets.length - 1];

    const p0 = {
      x: senderPos?.centerX ?? 200,
      y: (senderPos?.y ?? this.#stageHeight - 100) + 18,
    };
    const p2 = {
      x: receiverPos?.centerX ?? 600,
      y: (receiverPos?.y ?? this.#stageHeight - 100) + 18,
    };
    const arcLift = Math.max(90, Math.min(180, Math.abs(p2.x - p0.x) * 0.28 + 70));
    const p1 = {
      x: (p0.x + p2.x) / 2,
      y: Math.max(28, Math.min(p0.y, p2.y) - arcLift),
    };

    const arrivesAt = now + PAPER_PLANE_FLIGHT_DURATION_MS;
    const plane = {
      id: evt.id || `plane_${this.#planeSeq++}`,
      fromPetId: sender.id,
      toPetId: receiver.id,
      fromTag: dialogue.fromTag,
      toTag: dialogue.toTag,
      summary: dialogue.summary,
      receiverText: dialogue.receiverText,
      color: sender.color,
      p0,
      p1,
      p2,
      startedAt: now,
      durationMs: PAPER_PLANE_FLIGHT_DURATION_MS,
      arrivesAt,
      delivered: false,
    };

    this.#paperPlanes.push(plane);
    if (this.#paperPlanes.length > 16) {
      this.#paperPlanes = this.#paperPlanes.slice(-16);
    }

    sender.collabUntil = arrivesAt;
    sender.anim = "fold-paper-plane";
    if (receiver.id !== sender.id) {
      receiver.collabUntil = arrivesAt;
      receiver.anim = "catch-plane";
    }

    if (!this.#focusShield.active) {
      sender.bubble = {
        text: dialogue.senderText,
        kind: "collaborate",
        expiresAt: arrivesAt + 600,
      };
    }

    this.#refreshStates(now);
    return plane;
  }

  /**
   * Raise `NeedsYouAlert` when an approval/question card arrives.
   */
  onApprovalAsk(ask = {}, now = Date.now()) {
    this.#lastActivityAt = now;
    const pet =
      this.#findPetForEvent({
        sessionId: ask.sessionId,
        client: ask.client,
      }) ?? this.#pip;

    if (ask.askId) {
      pet.pendingAskIds.add(ask.askId);
    }
    pet.phase = "waiting";
    pet.baseState = PET_STAGE_STATES.NeedsYouAlert;
    pet.anim = "jump-alert";

    const dialogue = this.#director.mapToolToDialogue({
      toolName: ask.toolName ?? "approval",
      riskLevel: ask.riskLevel ?? "medium",
      status: "waiting",
      locale: this.#locale,
    });

    if (!this.#focusShield.active) {
      pet.bubble = {
        text: dialogue.text,
        kind: "waiting",
        expiresAt: now + 10_000,
      };
    }

    this.#refreshStates(now);
    return pet.id;
  }

  /**
   * Resolve an approval ask and transition into `HappyCelebrate` for 2.5s.
   */
  onApprovalResolved(evt = {}, now = Date.now()) {
    this.#lastActivityAt = now;
    const target =
      this.#findPetForEvent({
        sessionId: evt.sessionId,
        client: evt.client,
      }) ?? this.#pip;

    for (const pet of this.#getAllPetsRaw()) {
      if (evt.askId) {
        pet.pendingAskIds.delete(evt.askId);
      }
      if (pet.id === target.id && pet.phase === "waiting") {
        pet.phase = "idle";
        pet.baseState = PET_STAGE_STATES.IdleRoam;
      }
    }

    target.celebrateUntil = now + HAPPY_CELEBRATE_DURATION_MS;
    target.anim = "spin-cheer";

    if (!this.#focusShield.active) {
      const denied = evt.action === "deny";
      target.bubble = {
        text: denied
          ? this.#locale === "zh"
            ? "已拒绝并记录裁决！"
            : "Denied & logged safely!"
          : this.#locale === "zh"
            ? "批准通过！全速继续！"
            : "Approved! Full wings ahead!",
        kind: "happy",
        expiresAt: now + HAPPY_CELEBRATE_DURATION_MS,
      };
    }

    this.#refreshStates(now);
    return target.id;
  }

  /**
   * Toggle Focus Shield quiet backoff state.
   */
  setFocusShield(active, reason = "fullscreen", now = Date.now()) {
    const isActive = Boolean(active);
    this.#focusShield = {
      active: isActive,
      reason: isActive ? String(reason || "fullscreen") : "none",
      updatedAt: now,
    };
    this.#refreshStates(now);
    return { ...this.#focusShield };
  }

  /**
   * Interactive pet pat reaction.
   */
  patPet(petId = "pip", now = Date.now()) {
    this.#lastActivityAt = now;
    const pet = this.#findPetById(petId) ?? this.#pip;
    if (pet.baseState === PET_STAGE_STATES.Sleeping) {
      pet.baseState = PET_STAGE_STATES.IdleRoam;
    }
    pet.celebrateUntil = now + 2000;
    pet.anim = "sparkle";
    if (!this.#focusShield.active) {
      pet.bubble = {
        text:
          this.#locale === "zh"
            ? "啾啾！谢谢投喂摸头杀！"
            : "Chirp! Thanks for the head pat!",
        kind: "happy",
        expiresAt: now + 2000,
      };
    }
    this.#refreshStates(now);
    return pet.id;
  }

  /**
   * Explicitly request a dual-pet non-task social encounter (respects 15-min cooldown).
   */
  triggerSocialEncounter(petAId, petBId, now = Date.now()) {
    if (this.#focusShield.active) return null;
    const all = this.#getAllPetsRaw();
    const petA = (petAId ? this.#findPetById(petAId) : all[0]) ?? null;
    const petB =
      (petBId ? this.#findPetById(petBId) : all.find((p) => p.id !== petA?.id)) ??
      null;
    if (!petA || !petB || petA.id === petB.id) return null;

    const encounter = this.#director.tryTriggerSocialEncounter(petA, petB, now, {
      quotaPct: this.#quotaPct,
    });
    if (!encounter) return null;

    const until = now + SOCIAL_ENCOUNTER_DURATION_MS;
    petA.socialUntil = until;
    petB.socialUntil = until;
    petA.anim = encounter.animA;
    petB.anim = encounter.animB;
    petA.bubble = {
      text: encounter.lineA,
      kind: "social",
      expiresAt: until,
    };
    petB.bubble = {
      text: encounter.lineB,
      kind: "social",
      expiresAt: until,
    };
    this.#refreshStates(now);
    return encounter;
  }

  /**
   * Advance simulation clock: deliver PaperPlanes, expire celebrations/socials,
   * enter Sleeping after 15 min inactivity, and trigger proximity SocialEncounters.
   */
  tick(now = Date.now()) {
    this.#lastTickAt = now;

    // Deliver arrived PaperPlanes
    const remainingPlanes = [];
    for (const plane of this.#paperPlanes) {
      if (now >= plane.arrivesAt) {
        const receiver = this.#findPetById(plane.toPetId);
        if (receiver && !this.#focusShield.active) {
          receiver.bubble = {
            text: plane.receiverText,
            kind: "collaborate",
            expiresAt: now + PAPER_PLANE_BUBBLE_DURATION_MS,
          };
        }
      } else {
        remainingPlanes.push(plane);
      }
    }
    this.#paperPlanes = remainingPlanes;

    // Wake or sleep check
    const all = this.#getAllPetsRaw();
    const anyWorkingOrAlert = all.some(
      (p) =>
        p.pendingAskIds.size > 0 ||
        p.phase === "running" ||
        p.phase === "waiting" ||
        p.collabUntil > now ||
        p.celebrateUntil > now ||
        p.socialUntil > now,
    );

    if (
      !this.#focusShield.active &&
      !anyWorkingOrAlert &&
      this.#paperPlanes.length === 0 &&
      now - this.#lastActivityAt >= this.#sleepInactivityMs
    ) {
      for (const pet of all) {
        pet.baseState = PET_STAGE_STATES.Sleeping;
      }
    }

    this.#refreshStates(now);

    // Proximity-based idle SocialEncounter check (edge distance < 64px, global 15-min cooldown)
    if (
      !this.#focusShield.active &&
      this.#paperPlanes.length === 0 &&
      this.#director.canTriggerSocial(now)
    ) {
      const idlePets = all.filter(
        (p) => p.state === PET_STAGE_STATES.IdleRoam && !p.bubble,
      );
      if (idlePets.length >= 2) {
        const layout = resolveStageLayout({
          pets: this.#buildLayoutInputs(),
          stageWidth: this.#stageWidth,
          stageHeight: this.#stageHeight,
        });
        const posById = new Map(layout.pets.map((p) => [p.id, p]));
        const orderedIdle = idlePets
          .map((p) => ({ raw: p, pos: posById.get(p.id) }))
          .filter((item) => item.pos)
          .sort((a, b) => a.pos.centerX - b.pos.centerX);

        for (let i = 0; i < orderedIdle.length - 1; i++) {
          const a = orderedIdle[i];
          const b = orderedIdle[i + 1];
          const edgeGap =
            Math.abs(b.pos.centerX - a.pos.centerX) -
            (a.pos.sizePx + b.pos.sizePx) / 2;
          if (edgeGap < SOCIAL_TRIGGER_DISTANCE_PX) {
            this.triggerSocialEncounter(a.raw.id, b.raw.id, now);
            break;
          }
        }
      }
    }

    return this.getSnapshot(now);
  }

  #buildLayoutInputs() {
    return this.#getAllPetsRaw().map((pet) => ({
      id: pet.id,
      isMain: pet.isMain,
      name: pet.isMain
        ? t(this.#locale, "pet.mainPetName")
        : pet.nameDef?.[this.#locale] ?? pet.nameDef?.en ?? pet.client,
      scale: pet.scale,
      hostLabel: pet.hostLabel,
      client: pet.client,
      sessionId: pet.sessionId,
      environmentId: pet.environmentId,
      color: pet.color,
      phase: pet.phase,
      state: pet.state,
      anim: pet.anim,
      bubble: pet.bubble ? { text: pet.bubble.text, kind: pet.bubble.kind } : null,
      x: pet.x,
    }));
  }

  /**
   * Build the complete deterministic stage snapshot for HUD/WebApp/Rust.
   */
  getSnapshot(now = this.#lastTickAt) {
    this.#refreshStates(now);

    const layout = resolveStageLayout({
      pets: this.#buildLayoutInputs(),
      stageWidth: this.#stageWidth,
      stageHeight: this.#stageHeight,
    });

    // Persist resolved x anchors so subsequent updates remain stable
    for (const lp of layout.pets) {
      const raw = this.#findPetById(lp.id);
      if (raw) {
        raw.x = lp.centerX;
      }
    }

    const activePlanes = this.#paperPlanes.map((plane) => {
      const progress = Math.max(
        0,
        Math.min(1, (now - plane.startedAt) / Math.max(1, plane.durationMs)),
      );
      const sample = sampleQuadraticBezier(plane.p0, plane.p1, plane.p2, progress);
      return {
        id: plane.id,
        fromPetId: plane.fromPetId,
        toPetId: plane.toPetId,
        fromTag: plane.fromTag,
        toTag: plane.toTag,
        summary: plane.summary,
        color: plane.color,
        progress,
        x: sample.x,
        y: sample.y,
        angleDeg: sample.angleDeg,
        p0: plane.p0,
        p1: plane.p1,
        p2: plane.p2,
      };
    });

    const animatedPets = layout.pets.filter(
      (p) =>
        p.state === PET_STAGE_STATES.WorkingTool ||
        p.state === PET_STAGE_STATES.CollaboratingPaperPlane ||
        p.state === PET_STAGE_STATES.NeedsYouAlert ||
        p.state === PET_STAGE_STATES.HappyCelebrate ||
        p.state === PET_STAGE_STATES.SocialEncounter ||
        Boolean(p.bubbleBox),
    );
    const activeAnimationCount = animatedPets.length + activePlanes.length;
    const idleReady = activeAnimationCount === 0;

    const hitRects = [];
    for (const p of layout.pets) {
      hitRects.push({
        id: `pet-hit:${p.id}`,
        x: Math.round(p.centerX - p.width / 2),
        y: Math.round(p.y),
        w: Math.round(p.width),
        h: Math.round(p.height),
        interactive: true,
      });
      if (p.bubbleBox) {
        hitRects.push({
          id: p.bubbleBox.id,
          x: p.bubbleBox.x,
          y: p.bubbleBox.y,
          w: p.bubbleBox.w,
          h: p.bubbleBox.h,
          interactive: true,
        });
      }
    }

    return {
      locale: this.#locale,
      timestamp: now,
      pets: layout.pets,
      paperPlanes: activePlanes,
      focusShield: { ...this.#focusShield },
      layout: {
        stageWidth: layout.stageWidth,
        stageHeight: layout.stageHeight,
        paddingX: layout.paddingX,
        bubbles: layout.bubbles,
      },
      hitRects,
      bubbleCollisions: countBubbleCollisions(layout),
      activeAnimationCount,
      idleReady,
      socialCooldownRemainingMs: this.#director.getSocialBudgetRemainingMs(now),
    };
  }
}
