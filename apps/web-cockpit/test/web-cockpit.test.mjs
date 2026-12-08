import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { readdirSync, readFileSync } from "node:fs";
import path from "node:path";
import { describe, it } from "node:test";
import { fileURLToPath, pathToFileURL } from "node:url";

import {
  WEB_COCKPIT_ROUTES,
  applyPrivacyMask,
  getWebCockpitPublicDir,
  maskCost,
  maskEmail,
  maskPath,
  resolveStaticAsset,
} from "../src/index.mjs";
import {
  buildEventsUrl,
  getAuthToken,
} from "../public/shared/api.mjs";
import {
  normalizeClientLocale,
  resolveTheme,
  tClient,
} from "../public/shared/i18n-client.mjs";
import { buildHandoverReceiptModel } from "../public/shared/receipt3d.mjs";
import {
  SANDBOX_MAX_PAYLOAD_BYTES,
  buildSandboxSrcdoc,
  validateSandboxInboundMessage,
} from "../public/shared/sandbox-host.mjs";
import { createIdleAwareRafLoop } from "../public/shared/stage-loop.mjs";
import { buildHudViewModel, buildOrbSvgMarkup } from "../public/hud.mjs";
import {
  computeStageHitRects,
  detectObsPrivacyForced,
  sampleBezierPoint,
} from "../public/stage.mjs";

const PKG_ROOT = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");
const SRC_DIR = path.join(PKG_ROOT, "src");
const PUBLIC_DIR = getWebCockpitPublicDir();

function collectFiles(dir, extFilter) {
  const out = [];
  for (const entry of readdirSync(dir, { withFileTypes: true })) {
    const full = path.join(dir, entry.name);
    if (entry.isDirectory()) {
      out.push(...collectFiles(full, extFilter));
    } else if (extFilter(entry.name)) {
      out.push(full);
    }
  }
  return out;
}

describe("@magpie-deck/web-cockpit syntax, ESM imports, and HTML asset hygiene", () => {
  it("passes `node --check` on every .js/.mjs file under src/ and public/", () => {
    const files = [
      ...collectFiles(SRC_DIR, (n) => /\.(m?js)$/i.test(n)),
      ...collectFiles(PUBLIC_DIR, (n) => /\.(m?js)$/i.test(n)),
    ];
    assert.ok(files.length >= 9, `Expected >= 9 JS/MJS files, found ${files.length}`);

    for (const file of files) {
      const check = spawnSync(process.execPath, ["--check", file], {
        encoding: "utf8",
      });
      assert.equal(
        check.status,
        0,
        `node --check failed for ${file}:\n${check.stderr}`,
      );
    }
  });

  it("imports all public ESM modules cleanly in Node", async () => {
    const files = collectFiles(PUBLIC_DIR, (n) => /\.mjs$/i.test(n));
    for (const file of files) {
      const mod = await import(pathToFileURL(file).href);
      assert.ok(mod && Object.keys(mod).length > 0, `${file} must export symbols`);
    }
  });

  it("uses relative URLs only, zero loading=lazy, and zero inline scripts in HTML files", () => {
    const htmlFiles = collectFiles(PUBLIC_DIR, (n) => /\.html$/i.test(n));
    assert.equal(htmlFiles.length, 3);
    for (const file of htmlFiles) {
      const html = readFileSync(file, "utf8");
      assert.equal(/loading\s*=\s*["']lazy["']/i.test(html), false, `${file} must not use loading="lazy"`);
      assert.equal(/<script(?![^>]*\bsrc=)[^>]*>/i.test(html), false, `${file} must not contain inline <script>`);
      assert.equal(/(?:src|href)\s*=\s*["']\//i.test(html), false, `${file} must use relative asset paths (no leading '/')`);
    }
  });
});

describe("@magpie-deck/web-cockpit static whitelist & traversal protection", () => {
  it("serves all whitelisted routes and /stage/<asset> aliases while blocking traversal", () => {
    assert.ok(Object.keys(WEB_COCKPIT_ROUTES).length >= 15);
    assert.equal(resolveStaticAsset("/")?.relativePath, "cockpit.html");
    assert.equal(resolveStaticAsset("/cockpit.html")?.relativePath, "cockpit.html");
    assert.equal(resolveStaticAsset("/stage.html")?.relativePath, "stage.html");
    assert.equal(resolveStaticAsset("/stage/obs")?.relativePath, "stage-obs.html");
    assert.equal(resolveStaticAsset("/stage-obs.html")?.relativePath, "stage-obs.html");
    assert.equal(resolveStaticAsset("/stage/stage.mjs")?.relativePath, "stage.mjs");
    assert.equal(resolveStaticAsset("/stage/stage.css")?.relativePath, "stage.css");
    assert.equal(resolveStaticAsset("/stage/shared/receipt3d.mjs")?.relativePath, "shared/receipt3d.mjs");
    assert.equal(resolveStaticAsset("/shared/sandbox-host.mjs")?.contentType, "application/javascript; charset=utf-8");

    // Traversal & unknown paths must return null
    assert.equal(resolveStaticAsset("/../package.json"), null);
    assert.equal(resolveStaticAsset("/shared/../../package.json"), null);
    assert.equal(resolveStaticAsset("/%2e%2e/package.json"), null);
    assert.equal(resolveStaticAsset("/stage/..\\package.json"), null);
    assert.equal(resolveStaticAsset("/unknown-file.txt"), null);
    assert.equal(resolveStaticAsset("/stage/"), null);
  });
});

describe("@magpie-deck/web-cockpit privacy, i18n, and token handoff", () => {
  it("masks projectPath, accountEmail, and costUsd deterministically", () => {
    assert.equal(maskPath("C:\\Users\\alice\\secret-repo"), "~/proj/***");
    assert.equal(maskEmail("alice@corp.local"), "a***@***");
    assert.equal(maskEmail("bad-email"), "***@***");
    assert.equal(maskCost(12.34), "$**.**");

    const masked = applyPrivacyMask(
      {
        accountEmail: "alice@corp.local",
        sessions: [
          {
            id: "s1",
            projectPath: "E:\\secret\\repo",
            tokens24h: { in: 100, out: 50, costUsd: 1.25 },
          },
        ],
        asks: [{ askId: "a1", rawArguments: "rm -rf /tmp/x" }],
        usageSummary: { totalTokens: 150, totalCostUsd: 1.25 },
      },
      true,
    );
    assert.equal(masked.privacyMode, true);
    assert.equal(masked.accountEmail, "a***@***");
    assert.equal(masked.sessions[0].projectPath, "~/proj/***");
    assert.equal(masked.sessions[0].tokens24h.costUsd, "$**.**");
    assert.equal(masked.asks[0].rawArguments, "***");
    assert.equal(masked.usageSummary.totalCostUsd, "$**.**");
  });

  it("supports en/zh i18n and dark/light/auto theme resolution", () => {
    assert.equal(normalizeClientLocale("zh-CN"), "zh");
    assert.equal(normalizeClientLocale("en-US"), "en");
    assert.equal(tClient("zh", "hudModes.orb"), "双环星体");
    assert.equal(tClient("en", "hudModes.orb"), "Orb");
    assert.equal(resolveTheme("dark"), "dark");
    assert.equal(resolveTheme("light"), "light");
    assert.equal(resolveTheme("auto", () => ({ matches: true })), "light");
    assert.equal(resolveTheme("auto", () => ({ matches: false })), "dark");
  });

  it("resolves token in __MAGPIE_TOKEN__ -> #token= -> sessionStorage order and builds SSE URL", () => {
    const store = new Map();
    const storage = {
      getItem: (k) => store.get(k) ?? null,
      setItem: (k, v) => store.set(k, v),
    };

    let replacedUrl = null;
    const winWithHash = {
      location: { pathname: "/cockpit.html", search: "", hash: "#token=frag-tok-123" },
      history: { replaceState: (_s, _t, u) => { replacedUrl = u; } },
    };
    assert.equal(getAuthToken({ win: winWithHash, storage }), "frag-tok-123");
    assert.equal(replacedUrl, "/cockpit.html");
    assert.equal(store.get("magpie_deck_token"), "frag-tok-123");

    const winInjected = {
      __MAGPIE_TOKEN__: "injected-tok-999",
      location: { pathname: "/stage.html", search: "", hash: "#token=other" },
    };
    assert.equal(getAuthToken({ win: winInjected, storage }), "injected-tok-999");
    assert.equal(buildEventsUrl("tok/abc"), "/api/events?token=tok%2Fabc");
  });
});

describe("@magpie-deck/web-cockpit receipt3d, sandbox-host, stage-loop, hud & stage helpers", () => {
  it("builds Away Handover Receipt 2.0 model and enforces privacy masking", () => {
    const receipt = {
      schema: "magpie-deck.handover-receipt.v2",
      orderNo: "MD-TEST-01",
      generatedAt: 1_700_000_000_000,
      durationMs: 45 * 60_000,
      stamp: "1 NEEDS REVIEW",
      sessions: {
        total: 3,
        running: 1,
        waiting: 1,
        idle: 1,
        unknown: 0,
        reviewItems: [
          {
            sessionId: "s1",
            client: "codex",
            hostLabel: "Dev-PC",
            phase: "waiting",
            projectPath: "C:\\secret\\project",
            reason: "needs-decision",
          },
        ],
      },
      approvals: {
        pendingCount: 1,
        resolvedCount: 2,
        highRiskPendingCount: 0,
        items: [{ askId: "ask-1", toolName: "npm test", riskLevel: "low", summary: "Run tests" }],
      },
      usage: {
        tokensIn: 1200,
        tokensOut: 800,
        cacheRead: 3000,
        totalTokens: 5000,
        cacheHitRate: 0.714,
        costUsd: 1.42,
        costQuality: "exact",
      },
      quotas: { lowestRemainingPct: 68, rateLimitedCount: 0 },
    };

    const unmasked = buildHandoverReceiptModel(receipt, { locale: "en", theme: "cyber", privacyMode: false });
    assert.equal(unmasked.theme, "cyber");
    assert.equal(unmasked.usage.costText, "$1.42");
    assert.equal(unmasked.sessions.reviewItems[0].projectPath, "C:\\secret\\project");

    const masked = buildHandoverReceiptModel(receipt, { locale: "zh", theme: "thermal", privacyMode: true });
    assert.equal(masked.privacyMode, true);
    assert.equal(masked.usage.costText, "$**.**");
    assert.equal(masked.sessions.reviewItems[0].projectPath, "~/proj/***");
  });

  it("enforces sandbox-host CSP connect-src 'none', <= 64KB payload limit, and userActivation", () => {
    const srcdoc = buildSandboxSrcdoc({ title: "Demo Plugin", bodyHtml: "<p>Hi</p>" });
    assert.match(srcdoc, /connect-src 'none'/);

    const valid = validateSandboxInboundMessage(
      {
        type: "magpie-deck:action",
        action: "refresh-request",
        userActivation: true,
        payload: { ok: 1 },
      },
      { userActivationActive: true },
    );
    assert.equal(valid.ok, true);

    const noActivation = validateSandboxInboundMessage(
      {
        type: "magpie-deck:action",
        action: "refresh-request",
        userActivation: true,
      },
      { userActivationActive: false },
    );
    assert.equal(noActivation.ok, false);
    assert.equal(noActivation.code, "USER_ACTIVATION_REQUIRED");

    const missingFlag = validateSandboxInboundMessage({
      type: "magpie-deck:action",
      action: "refresh-request",
    });
    assert.equal(missingFlag.ok, false);
    assert.equal(missingFlag.code, "USER_ACTIVATION_REQUIRED");

    const oversized = validateSandboxInboundMessage(
      {
        type: "magpie-deck:action",
        action: "big-dump",
        userActivation: true,
        payload: { blob: "x".repeat(SANDBOX_MAX_PAYLOAD_BYTES + 100) },
      },
      { userActivationActive: true },
    );
    assert.equal(oversized.ok, false);
    assert.equal(oversized.code, "PAYLOAD_TOO_LARGE");
  });

  it("suspends RAF completely (0 fps) when idle and wakes on active animation", () => {
    let active = false;
    const queuedCallbacks = new Map();
    let seq = 1;
    const states = [];

    const loop = createIdleAwareRafLoop({
      isActive: () => active,
      onFrame: () => active,
      onStateChange: (s) => states.push(s.fpsMode),
      requestFrame: (cb) => {
        const id = seq++;
        queuedCallbacks.set(id, cb);
        return id;
      },
      cancelFrame: (id) => queuedCallbacks.delete(id),
    });

    // Idle at start -> does not schedule RAF (0 fps)
    assert.equal(loop.wake(), false);
    assert.equal(queuedCallbacks.size, 0);
    assert.equal(loop.getStats().fpsMode, "idle-0fps");

    // Wake when animation starts
    active = true;
    assert.equal(loop.wake(), true);
    assert.equal(queuedCallbacks.size, 1);
    assert.equal(loop.getStats().fpsMode, "active");

    // Step one active frame -> reschedules
    const [firstId, firstCb] = [...queuedCallbacks.entries()][0];
    queuedCallbacks.delete(firstId);
    firstCb(100);
    assert.equal(queuedCallbacks.size, 1);

    // Become idle -> next frame suspends back to 0 fps
    active = false;
    const [secondId, secondCb] = [...queuedCallbacks.entries()][0];
    queuedCallbacks.delete(secondId);
    secondCb(116);
    assert.equal(queuedCallbacks.size, 0);
    assert.equal(loop.getStats().fpsMode, "idle-0fps");
    assert.equal(loop.getStats().suspendCount, 1);
    assert.deepEqual(states, ["active", "idle-0fps"]);
  });

  it("computes HUD Orb SVG, Bezier plane points, OBS forced privacy, and hit rects", () => {
    const orb = buildOrbSvgMarkup({ quotaPct: 75, running: 2, waiting: 1, total: 4 });
    assert.match(orb, /<svg[^>]+hud-orb-svg/);
    assert.match(orb, /2\/1/);
    assert.match(orb, /75%/);

    const hudVm = buildHudViewModel(
      {
        hudMode: "dock",
        asks: [{ askId: "a1", toolName: "bash", rawArguments: "ls" }],
        sessions: [{ id: "s1", projectPath: "/secret/repo" }],
      },
      { privacyMode: true },
    );
    assert.equal(hudVm.mode, "dock");
    assert.equal(hudVm.asks[0].slotBadge, "Alt+1");
    assert.equal(hudVm.sessions[0].projectPath, "~/proj/***");

    const mid = sampleBezierPoint({ x: 0, y: 100 }, { x: 100, y: 0 }, { x: 200, y: 100 }, 0.5);
    assert.equal(mid.x, 100);
    assert.equal(mid.y, 50);

    assert.equal(
      detectObsPrivacyForced(
        { documentElement: { dataset: { obs: "1" } } },
        { location: { pathname: "/stage/obs", search: "" } },
      ),
      true,
    );
    assert.deepEqual(computeStageHitRects({ obsMode: true, stageState: { hitRects: [{ id: "x", x: 1, y: 2, w: 3, h: 4 }] } }), []);
    const rects = computeStageHitRects({
      obsMode: false,
      stageState: { hitRects: [{ id: "pet-hit:pip", x: 10, y: 20, w: 84, h: 84, interactive: true }] },
    });
    assert.equal(rects.length, 1);
    assert.equal(rects[0].id, "pet-hit:pip");
  });
});
