/**
 * @fileoverview Tests for @magpie-deck/plugin-im-bus (auth bindings, group/danmaku isolation, #1/#1n/@1, high-risk breaker, and daemon HTTP routes).
 */

import { describe, it } from "node:test";
import assert from "node:assert/strict";
import { mkdtempSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { startDaemon } from "../../../apps/daemon/src/index.mjs";
import {
  MANIFEST,
  buildOneBotSendAction,
  buildQqOfficialMarkdownCard,
  buildWeComApprovalCard,
  normalizeBilibiliDanmaku,
  normalizeOneBotV11Inbound,
  normalizeWechatGatewayInbound,
  parseImCommand,
  verifyWeComSignature,
} from "../src/index.mjs";

describe("@magpie-deck/plugin-im-bus", () => {
  it("parses IM commands and builds WeCom/QQ/OneBot protocol payloads cleanly", () => {
    assert.equal(MANIFEST.id, "@builtin/im-bus");
    assert.equal(parseImCommand("/bind 123456").code, "123456");
    assert.equal(parseImCommand("/stat").type, "stat");
    assert.equal(parseImCommand("#2n").action, "deny");
    assert.equal(parseImCommand("@1 run tests only").message, "run tests only");
    assert.equal(parseImCommand("#投喂").cue, "feed");

    const sigOk = verifyWeComSignature({
      token: "tok",
      timestamp: "17000",
      nonce: "abc",
      signature: "invalid",
    });
    assert.equal(sigOk, false);

    assert.throws(
      () => normalizeWechatGatewayInbound({ user_id: "u1", raw_message: "/stat" }),
      { code: "GATEWAY_DISCLAIMER_REQUIRED" },
    );
    const gw = normalizeWechatGatewayInbound(
      { user_id: "u1", nickname: "Maple", raw_message: "/stat", message_type: "private" },
      { riskDisclaimerAccepted: true },
    );
    assert.equal(gw.channel, "wechat-kf");
    assert.equal(gw.isGroup, false);

    const ob = normalizeOneBotV11Inbound({ user_id: 1001, group_id: 999, message_type: "group", raw_message: "#1" });
    assert.equal(ob.isGroup, true);
    assert.equal(buildOneBotSendAction({ isGroup: false, targetId: "1001", text: "ok" }).action, "send_private_msg");

    const hiCard = buildWeComApprovalCard({ askId: "a1", riskLevel: "critical", summary: "rm -rf" }, { index: 1, locale: "zh" });
    assert.equal(hiCard.card.quickAllowDisabled, true);
    const qqCard = buildQqOfficialMarkdownCard({ askId: "a1", riskLevel: "low", summary: "npm test" }, { index: 1, locale: "zh" });
    assert.equal(qqCard.keyboard.content.rows[0].buttons.length, 2);
  });

  it("blocks unbound UID & group control 100%, enforces IM rk>=2 circuit breaker, isolates Bilibili danmaku, and binds private /bind flow on real magpie-deckd", async () => {
    const homeDir = mkdtempSync(join(tmpdir(), "magpie-im-bus-"));
    const daemon = await startDaemon({ homeDir, walCheckpointIntervalMs: 0 });
    try {
      daemon.truthEngine.upsertSession({
        id: "im-s1",
        environmentId: daemon.environmentId,
        hostLabel: "Office-PC",
        client: "claude",
        originMode: "attached-external",
        title: "Verify build",
        projectPath: "E:/secret-client/proj",
        phase: "waiting",
        source: { kind: "events", verified: true, observedAt: Date.now() },
      });

      const lowAsk = daemon.approvalGate.createAsk({
        askId: "ask_im_low",
        sessionId: "im-s1",
        environmentId: daemon.environmentId,
        toolName: "read_file",
        summary: "Read package.json",
        rawArguments: '{"path":"package.json"}',
      });
      const highAsk = daemon.approvalGate.createAsk({
        askId: "ask_im_hi",
        sessionId: "im-s1",
        environmentId: daemon.environmentId,
        toolName: "run_command",
        summary: "Force push main",
        rawArguments: "git push origin main --force",
      });

      const headers = { Authorization: `Bearer ${daemon.token}`, "Content-Type": "application/json" };

      // 1. Unbound UID blocked 403
      const unboundRes = await fetch(`${daemon.baseUrl}/api/im/inbound/wecom`, {
        method: "POST",
        headers,
        body: JSON.stringify({ externalUid: "stranger_1", text: "/stat" }),
      });
      assert.equal(unboundRes.status, 403);
      assert.equal((await unboundRes.json()).code, "IM_UNAUTHORIZED");

      // 2. Issue bind code -> reject group binding -> accept private binding
      const codeResp = await fetch(`${daemon.baseUrl}/api/im/bind-code`, {
        method: "POST",
        headers,
        body: JSON.stringify({ channel: "wecom" }),
      }).then((r) => r.json());
      assert.match(codeResp.code, /^\d{6}$/);

      const groupBindRes = await fetch(`${daemon.baseUrl}/api/im/inbound/wecom`, {
        method: "POST",
        headers,
        body: JSON.stringify({ externalUid: "owner_wx", isGroup: true, text: `/bind ${codeResp.code}` }),
      });
      assert.equal(groupBindRes.status, 403);
      assert.equal((await groupBindRes.json()).code, "IM_GROUP_BIND_FORBIDDEN");

      const privateBindRes = await fetch(`${daemon.baseUrl}/api/im/inbound/wecom`, {
        method: "POST",
        headers,
        body: JSON.stringify({ externalUid: "owner_wx", displayName: "Hongmaple", isGroup: false, text: `/bind ${codeResp.code}` }),
      });
      assert.equal(privateBindRes.status, 200);
      assert.equal((await privateBindRes.json()).binding.externalUid, "owner_wx");

      // 3. Even a bound UID in a GROUP chat is blocked 403 on decide/control
      const groupDecideRes = await fetch(`${daemon.baseUrl}/api/im/inbound/wecom`, {
        method: "POST",
        headers,
        body: JSON.stringify({ externalUid: "owner_wx", isGroup: true, text: "#1" }),
      });
      assert.equal(groupDecideRes.status, 403);

      // 4. Check /list & high-risk #1 circuit breaker (403), then low-risk allow
      const listRes = await fetch(`${daemon.baseUrl}/api/im/inbound/wecom`, {
        method: "POST",
        headers,
        body: JSON.stringify({ externalUid: "owner_wx", text: "/list" }),
      }).then((r) => r.json());
      assert.equal(listRes.sessions.length, 1);

      // Determine pending indices returned by listAsks (DESC created_at; lowAsk then highAsk)
      const pending = daemon.approvalGate.listAsks({ status: "pending" });
      const hiIdx = pending.findIndex((a) => a.askId === highAsk.askId) + 1;
      const loIdx = pending.findIndex((a) => a.askId === lowAsk.askId) + 1;

      const imHiBlock = await fetch(`${daemon.baseUrl}/api/im/inbound/wecom`, {
        method: "POST",
        headers,
        body: JSON.stringify({ externalUid: "owner_wx", text: `#${hiIdx}` }),
      });
      assert.equal(imHiBlock.status, 403);
      assert.equal((await imHiBlock.json()).code, "HIGH_RISK_CIRCUIT_BREAKER");

      const imLoOk = await fetch(`${daemon.baseUrl}/api/im/inbound/wecom`, {
        method: "POST",
        headers,
        body: JSON.stringify({ externalUid: "owner_wx", text: `#${loIdx}` }),
      });
      assert.equal(imLoOk.status, 200);
      assert.equal((await imLoOk.json()).bySurface, "wecom");

      // 5. @1 targeted reply routes cleanly via mcpRouter
      const sendRes = await fetch(`${daemon.baseUrl}/api/im/inbound/wecom`, {
        method: "POST",
        headers,
        body: JSON.stringify({ externalUid: "owner_wx", text: "@1 please summarize only tests" }),
      });
      assert.equal(sendRes.status, 200);
      assert.equal((await sendRes.json()).targetSessionId, "im-s1");

      // 6. Bilibili live danmaku: #1 / @1 / /bind physically forbidden 403; #投喂 allowed & sanitized
      const danmakuBlocked = await fetch(`${daemon.baseUrl}/api/im/inbound/bilibili-danmaku`, {
        method: "POST",
        headers,
        body: JSON.stringify({ rawPayload: { uid: 99, uname: "ViewerAlice", msg: "#1" } }),
      });
      assert.equal(danmakuBlocked.status, 403);
      assert.equal((await danmakuBlocked.json()).code, "IM_DANMAKU_CONTROL_FORBIDDEN");

      const danmakuFeed = await fetch(`${daemon.baseUrl}/api/im/inbound/bilibili-danmaku`, {
        method: "POST",
        headers,
        body: JSON.stringify({ rawPayload: { uid: 99, uname: "ViewerAlice", msg: "#投喂" } }),
      }).then((r) => r.json());
      assert.equal(danmakuFeed.ok, true);
      assert.equal(danmakuFeed.cue, "feed");
      assert.equal(danmakuFeed.senderAlias, normalizeBilibiliDanmaku({ uname: "ViewerAlice" }).displayName);
      assert.equal(JSON.stringify(danmakuFeed).includes("secret-client"), false);
    } finally {
      await daemon.stop();
      rmSync(homeDir, { recursive: true, force: true });
    }
  });
});
