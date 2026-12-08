import { describe, it } from "node:test";
import assert from "node:assert/strict";
import { mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import {
  BUBBLE_PUSH_PX,
  COMPANION_PET_SCALE,
  DEFAULT_PIP_PETPACK,
  DEFAULT_SOCIAL_COOLDOWN_MS,
  DialogueDirector,
  HAPPY_CELEBRATE_DURATION_MS,
  MAIN_PET_SCALE,
  MAX_COMPANION_PETS,
  MIN_PET_SPACING_PX,
  PAPER_PLANE_FLIGHT_DURATION_MS,
  PET_STAGE_STATES,
  PetStageEngine,
  SLEEP_INACTIVITY_MS,
  SOCIAL_SCRIPTS,
  countBubbleCollisions,
  formatPaperPlaneDialogue,
  getPetSizePx,
  loadPetPack,
  mapToolToDialogue,
  resolveStageLayout,
  sampleQuadraticBezier,
  validatePetPack,
} from "../src/index.mjs";

describe("@magpie-deck/pet-engine PetPack v1", () => {
  it("validates DEFAULT_PIP_PETPACK and loads from object, JSON string, and directory", () => {
    const check = validatePetPack(DEFAULT_PIP_PETPACK);
    assert.equal(check.ok, true, check.errors.join("; "));
    assert.equal(DEFAULT_PIP_PETPACK.schema, "magpie-deck.petpack.v1");
    assert.equal(DEFAULT_PIP_PETPACK.id, "pip-cyber-magpie");

    const fromObj = loadPetPack(structuredClone(DEFAULT_PIP_PETPACK));
    assert.equal(Object.isFrozen(fromObj), true);
    assert.equal(fromObj.name.zh, "小鹊 · 赛博灵鹊");

    const fromJson = loadPetPack(JSON.stringify(DEFAULT_PIP_PETPACK));
    assert.equal(fromJson.id, "pip-cyber-magpie");

    const tmp = mkdtempSync(join(tmpdir(), "magpie-petpack-"));
    try {
      writeFileSync(
        join(tmp, "petpack.json"),
        JSON.stringify(DEFAULT_PIP_PETPACK),
        "utf8",
      );
      const fromDir = loadPetPack(tmp);
      assert.equal(fromDir.renderer, "svg-rig");
    } finally {
      rmSync(tmp, { recursive: true, force: true });
    }
  });

  it("rejects path traversal in fallbackMedia and invalid PetPack schemas", () => {
    const traversal = {
      ...structuredClone(DEFAULT_PIP_PETPACK),
      fallbackMedia: { webmAlpha: "../secret/assets/" },
    };
    const res = validatePetPack(traversal);
    assert.equal(res.ok, false);
    assert.ok(res.errors.some((e) => e.includes("fallbackMedia")));
    assert.throws(() => loadPetPack(traversal), /Invalid PetPack/);

    assert.throws(
      () => loadPetPack({ schema: "wrong.v0", id: "x" }),
      /Invalid PetPack/,
    );
  });
});

describe("@magpie-deck/pet-engine 1D repulsion physics & zero-overlap bubble solver", () => {
  it("enforces Pip 84px, companion 68px, >= 96px spacing, and +40px bubble push", () => {
    assert.equal(getPetSizePx(MAIN_PET_SCALE), 84);
    assert.equal(getPetSizePx(COMPANION_PET_SCALE), 68);
    assert.equal(MIN_PET_SPACING_PX, 96);
    assert.equal(BUBBLE_PUSH_PX, 40);

    // Cram 4 pets onto identical x coordinate without bubbles
    const noBubbleLayout = resolveStageLayout({
      stageWidth: 1280,
      stageHeight: 720,
      pets: [
        { id: "pip", isMain: true, scale: MAIN_PET_SCALE, x: 500 },
        { id: "c1", isMain: false, scale: COMPANION_PET_SCALE, x: 500 },
        { id: "c2", isMain: false, scale: COMPANION_PET_SCALE, x: 500 },
        { id: "c3", isMain: false, scale: COMPANION_PET_SCALE, x: 500 },
      ],
    });
    const sortedNoBubble = [...noBubbleLayout.pets].sort((a, b) => a.centerX - b.centerX);
    for (let i = 0; i < sortedNoBubble.length - 1; i++) {
      const gap = sortedNoBubble[i + 1].centerX - sortedNoBubble[i].centerX;
      assert.ok(gap >= MIN_PET_SPACING_PX - 0.01, `Expected >= 96px gap, got ${gap}`);
    }

    // Now add bubbles on adjacent pets: separation increases by +40px
    const bubbleLayout = resolveStageLayout({
      stageWidth: 1280,
      stageHeight: 720,
      pets: [
        { id: "pip", isMain: true, scale: MAIN_PET_SCALE, x: 500, bubble: { text: "Checking tests!" } },
        { id: "c1", isMain: false, scale: COMPANION_PET_SCALE, x: 500, bubble: { text: "Editing module!" } },
      ],
    });
    const pair = [...bubbleLayout.pets].sort((a, b) => a.centerX - b.centerX);
    const pushedGap = pair[1].centerX - pair[0].centerX;
    assert.ok(
      pushedGap >= MIN_PET_SPACING_PX + BUBBLE_PUSH_PX - 0.01,
      `Expected >= ${MIN_PET_SPACING_PX + BUBBLE_PUSH_PX}px bubble-pushed gap, got ${pushedGap}`,
    );
  });

  it("achieves 0 bubble collisions for 2 to 6 pets bubbling simultaneously (wide & tight stages)", () => {
    for (const stageWidth of [1280, 760]) {
      for (const count of [2, 3, 4, 5, 6]) {
        const pets = Array.from({ length: count }, (_, idx) => ({
          id: idx === 0 ? "pip" : `comp-${idx}`,
          isMain: idx === 0,
          scale: idx === 0 ? MAIN_PET_SCALE : COMPANION_PET_SCALE,
          x: 380 + idx * 12,
          bubble: {
            text:
              idx % 2 === 0
                ? `正在运行第 ${idx + 1} 号多桌宠验证测试咯！`
                : `Running verification suite #${idx + 1} on dock!`,
          },
        }));

        const layout = resolveStageLayout({ pets, stageWidth, stageHeight: 720 });
        assert.equal(layout.bubbles.length, count);
        assert.equal(
          countBubbleCollisions(layout),
          0,
          `Expected 0 bubble collisions for count=${count} at width=${stageWidth}`,
        );
        assert.equal(layout.collisions, 0);
      }
    }
  });

  it("samples quadratic Bezier trajectory and heading angle cleanly", () => {
    const p0 = { x: 100, y: 600 };
    const p1 = { x: 350, y: 400 };
    const p2 = { x: 600, y: 600 };

    const start = sampleQuadraticBezier(p0, p1, p2, 0);
    assert.equal(start.x, 100);
    assert.equal(start.y, 600);

    const mid = sampleQuadraticBezier(p0, p1, p2, 0.5);
    assert.equal(mid.x, 350);
    assert.equal(mid.y, 500);
    assert.equal(mid.angleDeg, 0);

    const end = sampleQuadraticBezier(p0, p1, p2, 1);
    assert.equal(end.x, 600);
    assert.equal(end.y, 600);
  });
});

describe("@magpie-deck/pet-engine DialogueDirector & i18n", () => {
  it("contains >= 60 distinct bilingual social encounter scripts", () => {
    assert.ok(SOCIAL_SCRIPTS.length >= 60, `Expected >= 60 scripts, got ${SOCIAL_SCRIPTS.length}`);
    const ids = new Set();
    for (const script of SOCIAL_SCRIPTS) {
      assert.ok(!ids.has(script.id), `Duplicate script id ${script.id}`);
      ids.add(script.id);
      assert.ok(script.en.a.length > 0 && script.en.b.length > 0);
      assert.ok(script.zh.a.length > 0 && script.zh.b.length > 0);
    }
  });

  it("enforces global 15-minute non-task social cooldown without blocking task events", () => {
    assert.equal(DEFAULT_SOCIAL_COOLDOWN_MS, 15 * 60 * 1000);
    const director = new DialogueDirector({ locale: "zh" });
    const t0 = 1_700_000_000_000;

    const first = director.tryTriggerSocialEncounter({ id: "pip" }, { id: "pet:s1" }, t0, {
      quotaPct: 75,
    });
    assert.ok(first !== null);
    assert.equal(first.locale, "zh");

    // 14m59s later -> blocked
    const blocked = director.tryTriggerSocialEncounter(
      { id: "pip" },
      { id: "pet:s1" },
      t0 + 15 * 60 * 1000 - 1000,
    );
    assert.equal(blocked, null);

    // Task dialogues remain unblocked during social cooldown
    const toolDialog = director.mapToolToDialogue({
      toolName: "grep_search",
      status: "running",
      locale: "zh",
    });
    assert.equal(toolDialog.anim, "search-lens");
    assert.ok(toolDialog.text.length > 0);

    const planeDialog = director.formatPaperPlaneDialogue({
      fromClient: "claude",
      fromHostLabel: "Home-4090",
      toClient: "codex",
      toHostLabel: "Office-PC",
      locale: "en",
    });
    assert.ok(planeDialog.receiverText.includes("Home-4090"));

    // At exactly +15 minutes -> allowed again
    const second = director.tryTriggerSocialEncounter(
      { id: "pip" },
      { id: "pet:s1" },
      t0 + 15 * 60 * 1000,
    );
    assert.ok(second !== null);
    assert.notEqual(second.scriptId, first.scriptId);
  });

  it("sanitizes PaperPlane dialogue and maps tool calls in both en and zh", () => {
    const planeEn = formatPaperPlaneDialogue({
      fromClient: "codex",
      fromHostLabel: "C:\\Users\\secret\\repo\\src\\auth.ts --api-key=123",
      toClient: "claude",
      toHostLabel: "Dev-Box",
      locale: "en",
    });
    assert.equal(planeEn.receiverText.includes("C:\\Users"), false);
    assert.equal(planeEn.receiverText.includes("auth.ts"), false);
    assert.equal(planeEn.receiverText.includes("--api-key"), false);

    const errZh = mapToolToDialogue({
      toolName: "cargo test /secret/path",
      status: "error",
      locale: "zh",
    });
    assert.equal(errZh.anim, "startle-bristle");
    assert.equal(errZh.text.includes("/secret/path"), false);

    const waitEn = mapToolToDialogue({
      toolName: "bash",
      riskLevel: "high",
      status: "waiting",
      locale: "en",
    });
    assert.equal(waitEn.mood, "waiting");
    assert.equal(waitEn.anim, "jump-alert");
  });
});

describe("@magpie-deck/pet-engine PetStageEngine", () => {
  it("manages 1 Pip + max 5 prioritized companions with hostLabel and 8 states", () => {
    const t0 = 1_700_000_000_000;
    const engine = new PetStageEngine({
      locale: "en",
      hostLabel: "Main-PC",
      now: t0,
    });

    // 1. IdleRoam initial state
    const initial = engine.getSnapshot(t0);
    assert.equal(initial.pets.length, 1);
    assert.equal(initial.pets[0].id, "pip");
    assert.equal(initial.pets[0].name, "Pip");
    assert.equal(initial.pets[0].scale, 1.0);
    assert.equal(initial.pets[0].state, PET_STAGE_STATES.IdleRoam);
    assert.equal(initial.idleReady, true);

    // 2. syncSessions: 7 sessions (including ended) -> max 5 companions prioritized waiting > running > idle
    const sessions = [
      { id: "s-ended", client: "qwen", hostLabel: "Box-E", phase: "ended", source: { observedAt: t0 } },
      { id: "s-idle-1", client: "gemini", hostLabel: "Box-I1", phase: "idle", source: { observedAt: t0 - 10 } },
      { id: "s-idle-2", client: "opencode", hostLabel: "Box-I2", phase: "idle", source: { observedAt: t0 } },
      { id: "s-run-1", client: "codex", hostLabel: "Home-4090", phase: "running", source: { observedAt: t0 } },
      { id: "s-run-2", client: "dsh", hostLabel: "Office-PC", phase: "running", source: { observedAt: t0 - 5 } },
      { id: "s-wait-1", client: "claude", hostLabel: "Laptop", phase: "waiting", source: { observedAt: t0 } },
      { id: "s-run-3", client: "antigravity", hostLabel: "Cloud", phase: "running", source: { observedAt: t0 + 5 } },
    ];
    const snapSynced = engine.syncSessions(sessions, t0 + 100);
    assert.equal(snapSynced.pets.length, 1 + MAX_COMPANION_PETS);
    const companions = snapSynced.pets.filter((p) => !p.isMain);
    assert.equal(companions.length, 5);
    assert.equal(companions[0].sessionId, "s-wait-1");
    assert.equal(companions[0].hostLabel, "Laptop");
    assert.equal(companions[0].scale, 0.82);
    assert.equal(companions[0].state, PET_STAGE_STATES.NeedsYouAlert);
    assert.equal(companions.some((c) => c.sessionId === "s-ended"), false);
    assert.equal(companions.some((c) => c.sessionId === "s-idle-1"), false);
    assert.equal(snapSynced.bubbleCollisions, 0);

    // 3. WorkingTool via onToolEvent
    engine.onToolEvent(
      { sessionId: "s-run-1", client: "codex", toolName: "cargo test", status: "running" },
      t0 + 200,
    );
    const snapTool = engine.getSnapshot(t0 + 200);
    const codexPet = snapTool.pets.find((p) => p.sessionId === "s-run-1");
    assert.equal(codexPet.state, PET_STAGE_STATES.WorkingTool);
    assert.ok(codexPet.bubbleBox !== null);

    // 4. CollaboratingPaperPlane lifecycle via onSendMessage
    engine.onSendMessage(
      {
        id: "msg-plane-1",
        fromSessionId: "s-run-1",
        fromClient: "codex",
        fromHostLabel: "Home-4090",
        toSessionId: "s-run-2",
        toClient: "dsh",
        toHostLabel: "Office-PC",
        text: "const secret = '/etc/passwd';",
      },
      t0 + 300,
    );
    const snapFlying = engine.tick(t0 + 300 + PAPER_PLANE_FLIGHT_DURATION_MS / 2);
    assert.equal(snapFlying.paperPlanes.length, 1);
    assert.equal(snapFlying.idleReady, false);
    assert.equal(
      snapFlying.pets.find((p) => p.sessionId === "s-run-1").state,
      PET_STAGE_STATES.CollaboratingPaperPlane,
    );
    assert.equal(snapFlying.paperPlanes[0].summary.includes("/etc/passwd"), false);

    // After plane lands -> delivered bubble on receiver
    const snapLanded = engine.tick(t0 + 300 + PAPER_PLANE_FLIGHT_DURATION_MS + 10);
    assert.equal(snapLanded.paperPlanes.length, 0);
    const dshPet = snapLanded.pets.find((p) => p.sessionId === "s-run-2");
    assert.ok(dshPet.bubbleBox.text.includes("Home-4090"));

    // 5. NeedsYouAlert + HappyCelebrate (2.5s)
    engine.onApprovalAsk(
      { askId: "ask-9", sessionId: "s-run-1", client: "codex", toolName: "git commit", riskLevel: "medium" },
      t0 + 3000,
    );
    assert.equal(
      engine.getSnapshot(t0 + 3000).pets.find((p) => p.sessionId === "s-run-1").state,
      PET_STAGE_STATES.NeedsYouAlert,
    );
    engine.onApprovalResolved(
      { askId: "ask-9", sessionId: "s-run-1", action: "allow-once" },
      t0 + 3500,
    );
    assert.equal(
      engine.getSnapshot(t0 + 3600).pets.find((p) => p.sessionId === "s-run-1").state,
      PET_STAGE_STATES.HappyCelebrate,
    );
    assert.notEqual(
      engine.tick(t0 + 3500 + HAPPY_CELEBRATE_DURATION_MS + 50).pets.find((p) => p.sessionId === "s-run-1").state,
      PET_STAGE_STATES.HappyCelebrate,
    );

    // 6. FocusShieldQuiet
    engine.setFocusShield(true, "fullscreen", t0 + 7000);
    const snapShield = engine.getSnapshot(t0 + 7000);
    assert.equal(snapShield.focusShield.active, true);
    assert.ok(snapShield.pets.every((p) => p.state === PET_STAGE_STATES.FocusShieldQuiet));
    assert.ok(snapShield.pets.every((p) => p.bubbleBox === null));
    engine.setFocusShield(false, "none", t0 + 8000);

    // 7. SocialEncounter + locale switch to zh
    engine.setLocale("zh");
    engine.syncSessions(
      [
        { id: "s-idle-a", client: "claude", hostLabel: "Desk", phase: "idle", source: { observedAt: t0 + 8000 } },
      ],
      t0 + 8500,
    );
    const enc = engine.triggerSocialEncounter("pip", "pet:s-idle-a", t0 + 9000);
    assert.ok(enc !== null);
    assert.equal(enc.locale, "zh");
    const snapSocial = engine.getSnapshot(t0 + 9000);
    assert.equal(snapSocial.pets[0].name, "小鹊");
    assert.equal(snapSocial.pets[0].state, PET_STAGE_STATES.SocialEncounter);
    assert.equal(snapSocial.pets[1].state, PET_STAGE_STATES.SocialEncounter);
    assert.equal(snapSocial.bubbleCollisions, 0);

    // 8. Sleeping after 15 min inactivity
    const snapSleep = engine.tick(t0 + 9000 + SLEEP_INACTIVITY_MS + 1000);
    assert.ok(snapSleep.pets.every((p) => p.state === PET_STAGE_STATES.Sleeping));
    assert.equal(snapSleep.idleReady, true);
  });
});
