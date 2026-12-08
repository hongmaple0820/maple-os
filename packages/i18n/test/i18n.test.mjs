import { describe, it } from "node:test";
import assert from "node:assert/strict";
import {
  LOCALES,
  DICTIONARIES,
  normalizeLocale,
  t,
  createTranslator,
  formatWearableAskSummary,
  formatImApprovalCard,
} from "../src/index.mjs";

describe("@magpie-deck/i18n dictionaries and lookup", () => {
  it("exports en and zh dictionaries covering all 9 required domains", () => {
    assert.deepEqual(LOCALES, ["en", "zh"]);
    const requiredDomains = [
      "common",
      "hud",
      "approvals",
      "truth",
      "workbench",
      "mesh",
      "im",
      "pet",
      "daemon",
    ];
    for (const loc of LOCALES) {
      for (const domain of requiredDomains) {
        assert.ok(DICTIONARIES[loc][domain], `Missing ${loc}.${domain}`);
      }
    }
  });

  it("normalizes locales and interpolates variables with fallback", () => {
    assert.equal(normalizeLocale("zh-CN"), "zh");
    assert.equal(normalizeLocale("zh_Hans"), "zh");
    assert.equal(normalizeLocale("en-US"), "en");
    assert.equal(normalizeLocale(undefined), "en");

    assert.equal(t("zh-CN", "hud.quotaRemaining", { pct: 42 }), "剩余 42%");
    assert.equal(t("en", "hud.quotaRemaining", { pct: 42 }), "42% remaining");
    assert.equal(t("zh", "nonexistent.key"), "nonexistent.key");

    const tr = createTranslator("zh-CN");
    assert.equal(tr.locale, "zh");
    assert.equal(tr.t("truth.unknownReasons.no-truth-source").length > 0, true);
  });

  it("covers all 6 closed-set truth unknown root codes in both languages", () => {
    const roots = [
      "no-truth-source",
      "no-evidence",
      "unread",
      "tap-mismatch",
      "decode",
      "seq-gap",
    ];
    for (const loc of LOCALES) {
      for (const root of roots) {
        const key = `truth.unknownReasons.${root}`;
        assert.notEqual(t(loc, key), key);
      }
    }
  });
});

describe("@magpie-deck/i18n wearable and IM formatters", () => {
  it("truncates wearable ask summary within maxBytes UTF-8 bytes", () => {
    const text = formatWearableAskSummary(
      "zh",
      {
        riskLevel: "low",
        client: "claude",
        summary: "执行超长的单元测试命令并检查所有模块的输出结果" + "字".repeat(40),
      },
      64,
    );
    assert.ok(Buffer.byteLength(text, "utf8") <= 64);
    assert.ok(text.endsWith("..."));
    assert.match(text, /^\[低危\]/);
  });

  it("disables quick allow on IM approval cards for high and critical risk", () => {
    const lowCard = formatImApprovalCard("en", {
      fenceToken: 7,
      kind: "approval",
      riskLevel: "low",
      hostLabel: "4090",
      client: "codex",
      summary: "Run npm test",
    });
    assert.equal(lowCard.quickAllowDisabled, false);
    assert.deepEqual(lowCard.actions, ["allow-once", "deny"]);
    assert.equal(lowCard.warning, null);

    const critCard = formatImApprovalCard("zh", {
      fenceToken: 8,
      kind: "approval",
      riskLevel: "critical",
      hostLabel: "4090",
      client: "claude",
      summary: "rm -rf /tmp/prod",
    });
    assert.equal(critCard.quickAllowDisabled, true);
    assert.deepEqual(critCard.actions, ["deny"]);
    assert.ok(critCard.warning.includes("禁用 IM 快捷放行"));
  });
});
