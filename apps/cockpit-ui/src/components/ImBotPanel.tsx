import React, { useCallback, useEffect, useMemo, useState } from "react";
import type { ApprovalAsk } from "../contracts/types";
import type { ImBindCodePayload, ImStatusPayload } from "../lib/apiTypes";
import type { DeckClient } from "../lib/client";
import type { Lang } from "../lib/i18n";

interface Props {
  client: DeckClient;
  lang: Lang;
  asks?: ApprovalAsk[];
  onStatusMessage: (msg: string) => void;
}

export const ImBotPanel: React.FC<Props> = ({ client, lang, asks = [], onStatusMessage }) => {
  const zh = lang === "zh";
  const [imData, setImData] = useState<ImStatusPayload | null>(null);
  const [bindChannel, setBindChannel] = useState<string>("wecom");
  const [bindChallenge, setBindChallenge] = useState<ImBindCodePayload["challenge"] | null>(null);

  const [wecomCorpId, setWecomCorpId] = useState("");
  const [wecomAgentId, setWecomAgentId] = useState("");
  const [wecomToken, setWecomToken] = useState("");
  const [wecomAesKey, setWecomAesKey] = useState("");
  const [wecomCorpSecret, setWecomCorpSecret] = useState("");
  const [onebotWsUrl, setOnebotWsUrl] = useState("");
  const [onebotAccessToken, setOnebotAccessToken] = useState("");
  const [qqGatewayUrl, setQqGatewayUrl] = useState("wss://api.sgroup.qq.com/websocket");
  const [qqBotToken, setQqBotToken] = useState("");
  const [feishuWebhookUrl, setFeishuWebhookUrl] = useState("");
  const [feishuWebhookSecret, setFeishuWebhookSecret] = useState("");
  const [feishuVerificationToken, setFeishuVerificationToken] = useState("");
  const [dingtalkWebhookUrl, setDingtalkWebhookUrl] = useState("");
  const [dingtalkWebhookSecret, setDingtalkWebhookSecret] = useState("");
  const [biliRoomId, setBiliRoomId] = useState("");
  const [pushChannel, setPushChannel] = useState<
    "wecom" | "qq-onebot" | "qq-official" | "feishu" | "dingtalk"
  >("wecom");
  const [pushToUser, setPushToUser] = useState("");
  const [pushTextBody, setPushTextBody] = useState("");
  const [pushAskId, setPushAskId] = useState("");
  const [pushBusy, setPushBusy] = useState(false);

  const loadStatus = useCallback(async () => {
    try {
      const res = await client.getImStatus();
      setImData(res);
      setWecomCorpId((prev) => prev || res.config.wecomCorpId || "");
      setWecomAgentId((prev) => prev || (res.config.wecomAgentId ? String(res.config.wecomAgentId) : ""));
      setOnebotWsUrl((prev) => prev || res.config.onebotWsUrl || "");
      setFeishuWebhookUrl((prev) => prev || res.config.feishuWebhookUrl || "");
      setDingtalkWebhookUrl((prev) => prev || res.config.dingtalkWebhookUrl || "");
      setBiliRoomId((prev) => prev || (res.config.bilibiliRoomId ? String(res.config.bilibiliRoomId) : ""));
    } catch (err) {
      onStatusMessage(err instanceof Error ? err.message : String(err));
    }
  }, [client, onStatusMessage]);

  useEffect(() => {
    void loadStatus();
  }, [loadStatus]);

  const status = imData?.status;
  const cfg = imData?.config;
  const bindings = imData?.bindings ?? [];
  const channelBindings = useMemo(
    () => bindings.filter((b) => b.channel === pushChannel),
    [bindings, pushChannel]
  );
  const selectedAsk = useMemo(
    () => asks.find((a) => a.askId === pushAskId) ?? asks[0] ?? null,
    [asks, pushAskId]
  );
  const selectedAskHighRisk =
    selectedAsk && (selectedAsk.riskLevel === "high" || selectedAsk.riskLevel === "critical");

  return (
    <div style={{ display: "flex", flexDirection: "column", gap: 12 }}>
      <div className="kpi-grid">
        <div className="card">
          <span className="kpi-sub">{zh ? "已绑定私钥 UID" : "Bound UIDs"}</span>
          <div className="kpi-val tabular">{status?.bindingsCount ?? 0}</div>
          <span className="kpi-sub">{zh ? "仅私聊 /bind 授权" : "DM /bind allowlist only"}</span>
        </div>
        <div className="card">
          <span className="kpi-sub">{zh ? "已拦截群聊指令" : "Blocked Group Cmds"}</span>
          <div className="kpi-val tabular">{status?.blockedGroupCommands ?? 0}</div>
          <span className="kpi-sub">{zh ? "群聊零审批策略" : "Group approval blocked"}</span>
        </div>
        <div className="card">
          <span className="kpi-sub">{zh ? "高危熔断拦截" : "High-Risk Breaker"}</span>
          <div className="kpi-val tabular">{status?.blockedHighRiskApprovals ?? 0}</div>
          <span className="kpi-sub">{zh ? "rk>=2 禁止 IM 一键放行" : "rk>=2 approve disabled"}</span>
        </div>
        <div className="card">
          <span className="kpi-sub">{zh ? "直播弹幕舞台事件" : "Danmaku Stage Events"}</span>
          <div className="kpi-val tabular">{status?.danmakuPetEvents ?? 0}</div>
          <span className="kpi-sub">{zh ? "物理隔离审批/终端" : "Isolated to pet stage"}</span>
        </div>
      </div>

      <div className="card">
        <div className="card-head">
          <h2 className="card-title">{zh ? "安全配对与已绑定用户" : "Private UID Binding & Allowlist"}</h2>
          <span className="md-pill">{bindings.length}</span>
        </div>
        <div className="reply-row" style={{ marginBottom: 10 }}>
          <select
            className="md-select"
            value={bindChannel}
            onChange={(e) => setBindChannel(e.target.value)}
          >
            <option value="wecom">{zh ? "企业微信 (WeCom)" : "WeCom"}</option>
            <option value="wechat-kf">{zh ? "微信客服 (WeChat KF)" : "WeChat KF"}</option>
            <option value="feishu">{zh ? "飞书官方机器人 (Feishu/Lark)" : "Feishu / Lark Official"}</option>
            <option value="dingtalk">{zh ? "钉钉官方机器人 (DingTalk)" : "DingTalk Official"}</option>
            <option value="qq-onebot">QQ (OneBot v11)</option>
            <option value="qq-official">{zh ? "QQ 官方机器人" : "QQ Official Bot"}</option>
            <option value="bilibili-dm">{zh ? "B站私信 (实验性)" : "Bilibili DM (Experimental)"}</option>
          </select>
          <button
            type="button"
            className="md-btn sm primary"
            onClick={async () => {
              try {
                const res = await client.issueImBindCode(bindChannel);
                setBindChallenge(res.challenge);
              } catch (err) {
                onStatusMessage(err instanceof Error ? err.message : String(err));
              }
            }}
          >
            {zh ? "生成一次性绑定码" : "Issue 6-Digit Bind Code"}
          </button>
        </div>

        {bindChallenge && (
          <div className="switch-row" style={{ marginBottom: 10 }}>
            <div>
              <div style={{ fontWeight: 600 }} className="mono">
                /bind {bindChallenge.code}
              </div>
              <div className="muted" style={{ fontSize: 11.5 }}>
                {zh
                  ? "请在 5 分钟内向机器人私聊发送上述指令；群聊将被网关静默拦截。"
                  : "Send this code via private DM within 5 minutes; group messages are blocked."}
              </div>
            </div>
            <span className="md-pill ok">{bindChallenge.channel ?? "any"}</span>
          </div>
        )}

        {bindings.length === 0 ? (
          <div className="empty-box">
            {zh
              ? "暂无已绑定 IM 用户。请生成一次性绑定码并在私聊发送 /bind <code>。"
              : "No bound IM users yet. Generate a bind code and send /bind <code> via DM."}
          </div>
        ) : (
          <div className="ask-list">
            {bindings.map((b) => (
              <div key={b.bindingId} className="switch-row">
                <div>
                  <div style={{ fontWeight: 600 }}>
                    {b.displayName || b.externalUid}{" "}
                    <span className="md-pill">{b.channel}</span>
                  </div>
                  <div className="muted mono" style={{ fontSize: 11 }}>
                    UID: {b.externalUid} · id: {b.bindingId}
                  </div>
                </div>
                <button
                  type="button"
                  className="md-btn sm danger"
                  onClick={async () => {
                    try {
                      await client.deleteImBinding(b.bindingId);
                      await loadStatus();
                    } catch (err) {
                      onStatusMessage(err instanceof Error ? err.message : String(err));
                    }
                  }}
                >
                  {zh ? "解除绑定" : "Revoke"}
                </button>
              </div>
            ))}
          </div>
        )}
      </div>

      <div className="two-col">
        <div className="card">
          <div className="card-head">
            <h2 className="card-title">{zh ? "企业微信 / 微信客服 (合规主轨)" : "WeCom / WeChat KF"}</h2>
            <span className={`md-pill ${status?.wecomConfigured ? "ok" : ""}`}>
              {status?.wecomConfigured ? (zh ? "已配置" : "Configured") : (zh ? "未配置" : "Unconfigured")}
            </span>
          </div>
          <div className="muted" style={{ fontSize: 11.5, marginBottom: 8 }}>
            {zh
              ? `回调路径: ${cfg?.wecomWebhookPath ?? "/webhook/wecom"}（请通过 Tailscale Funnel / Cloudflare Tunnel / 反代暴露为公网 HTTPS）`
              : `Callback path: ${cfg?.wecomWebhookPath ?? "/webhook/wecom"} (expose via Tailscale Funnel or Cloudflare Tunnel)`}
          </div>
          <div style={{ display: "flex", flexDirection: "column", gap: 8 }}>
            <input
              className="md-input"
              placeholder="Corp ID"
              value={wecomCorpId}
              onChange={(e) => setWecomCorpId(e.target.value)}
            />
            <input
              className="md-input"
              placeholder="Agent ID"
              value={wecomAgentId}
              onChange={(e) => setWecomAgentId(e.target.value)}
            />
            <input
              className="md-input"
              type="password"
              placeholder={
                cfg?.wecomTokenConfigured
                  ? (zh ? "Token (已保存，留空保持不变)" : "Token (saved; leave blank to keep)")
                  : "Callback Token"
              }
              value={wecomToken}
              onChange={(e) => setWecomToken(e.target.value)}
            />
            <input
              className="md-input"
              type="password"
              placeholder={
                cfg?.wecomEncodingAesKeyConfigured
                  ? (zh ? "EncodingAESKey (已保存，留空保持不变)" : "EncodingAESKey (saved)")
                  : "EncodingAESKey (43 chars)"
              }
              value={wecomAesKey}
              onChange={(e) => setWecomAesKey(e.target.value)}
            />
            <input
              className="md-input"
              type="password"
              placeholder={
                cfg?.wecomCorpSecretConfigured
                  ? (zh ? "CorpSecret (已保存，留空保持不变 · 主动推送必需)" : "CorpSecret (saved; required for outbound push)")
                  : (zh ? "CorpSecret (主动推送必需)" : "CorpSecret (required for outbound push)")
              }
              value={wecomCorpSecret}
              onChange={(e) => setWecomCorpSecret(e.target.value)}
            />
            <button
              type="button"
              className="md-btn sm primary"
              onClick={async () => {
                try {
                  await client.saveImConfig({
                    wecomCorpId,
                    wecomAgentId: wecomAgentId ? Number(wecomAgentId) : undefined,
                    wecomToken: wecomToken || undefined,
                    wecomEncodingAesKey: wecomAesKey || undefined,
                    wecomCorpSecret: wecomCorpSecret || undefined,
                  });
                  setWecomToken("");
                  setWecomAesKey("");
                  setWecomCorpSecret("");
                  await loadStatus();
                  onStatusMessage(zh ? "企业微信配置已保存" : "WeCom configuration saved");
                } catch (err) {
                  onStatusMessage(err instanceof Error ? err.message : String(err));
                }
              }}
            >
              {zh ? "保存企微配置" : "Save WeCom Config"}
            </button>
          </div>
        </div>

        <div className="card">
          <div className="card-head">
            <h2 className="card-title">{zh ? "QQ (OneBot v11) & B站直播剧场" : "QQ OneBot & Bilibili Live"}</h2>
            <span className={`md-pill ${status?.onebotConnected || status?.bilibiliLiveConnected ? "live" : ""}`}>
              {status?.onebotConnected || status?.bilibiliLiveConnected ? "ONLINE" : "IDLE"}
            </span>
          </div>
          <div style={{ display: "flex", flexDirection: "column", gap: 8 }}>
            <input
              className="md-input"
              placeholder="OneBot v11 WS (e.g. ws://127.0.0.1:3001)"
              value={onebotWsUrl}
              onChange={(e) => setOnebotWsUrl(e.target.value)}
            />
            <input
              className="md-input"
              type="password"
              placeholder={
                cfg?.onebotTokenConfigured
                  ? (zh ? "OneBot Token (已保存，留空保持)" : "OneBot Token (saved)")
                  : "OneBot Access Token (optional)"
              }
              value={onebotAccessToken}
              onChange={(e) => setOnebotAccessToken(e.target.value)}
            />
            <div className="muted mono" style={{ fontSize: 10.5 }}>
              {zh
                ? "反向 OneBot WS 接入端点: /api/im/onebot/ws?access_token=<Token>"
                : "Reverse OneBot WS endpoint: /api/im/onebot/ws?access_token=<Token>"}
            </div>
            <div style={{ display: "flex", gap: 8 }}>
              <button
                type="button"
                className="md-btn sm primary"
                onClick={async () => {
                  try {
                    await client.startOneBotWorker(onebotWsUrl, onebotAccessToken || undefined);
                    setOnebotAccessToken("");
                    await loadStatus();
                  } catch (err) {
                    onStatusMessage(err instanceof Error ? err.message : String(err));
                  }
                }}
              >
                {zh ? "连接 OneBot" : "Connect OneBot"}
              </button>
              <button
                type="button"
                className="md-btn sm"
                onClick={async () => {
                  await client.stopOneBotWorker();
                  await loadStatus();
                }}
              >
                {zh ? "断开" : "Disconnect"}
              </button>
            </div>

            <hr style={{ borderColor: "var(--line)", opacity: 0.4, width: "100%" }} />

            <div className="card-head" style={{ marginTop: 2 }}>
              <span style={{ fontSize: 12, fontWeight: 600 }}>
                {zh ? "QQ 官方机器人 Gateway (WebSocket)" : "QQ Official Bot Gateway (WebSocket)"}
              </span>
              <span className={`md-pill ${status?.qqOfficialConnected ? "live" : ""}`}>
                {status?.qqOfficialConnected ? "CONNECTED" : "IDLE"}
              </span>
            </div>
            <input
              className="md-input"
              placeholder="QQ Official Gateway URL (wss://api.sgroup.qq.com/websocket)"
              value={qqGatewayUrl}
              onChange={(e) => setQqGatewayUrl(e.target.value)}
            />
            <input
              className="md-input"
              type="password"
              placeholder={
                cfg?.qqOfficialTokenConfigured
                  ? (zh ? "QQ Bot Token (已保存，可留空或覆写)" : "QQ Bot Token (saved; enter to update)")
                  : "QQ Official Bot Token"
              }
              value={qqBotToken}
              onChange={(e) => setQqBotToken(e.target.value)}
            />
            <div style={{ display: "flex", gap: 8 }}>
              <button
                type="button"
                className="md-btn sm primary"
                disabled={
                  !qqGatewayUrl.trim() || (!qqBotToken.trim() && !cfg?.qqOfficialTokenConfigured)
                }
                onClick={async () => {
                  try {
                    await client.startQqOfficialWorker(
                      qqGatewayUrl.trim(),
                      qqBotToken.trim() || undefined
                    );
                    setQqBotToken("");
                    await loadStatus();
                    onStatusMessage(zh ? "QQ 官方 WebSocket 通道已启动" : "QQ Official WebSocket started");
                  } catch (err) {
                    onStatusMessage(err instanceof Error ? err.message : String(err));
                  }
                }}
              >
                {zh ? "启动 QQ 官方网关" : "Start QQ Official"}
              </button>
              <button
                type="button"
                className="md-btn sm"
                onClick={async () => {
                  try {
                    await client.stopQqOfficialWorker();
                    await loadStatus();
                  } catch (err) {
                    onStatusMessage(err instanceof Error ? err.message : String(err));
                  }
                }}
              >
                {zh ? "停止" : "Stop"}
              </button>
            </div>

            <hr style={{ borderColor: "var(--line)", opacity: 0.4, width: "100%" }} />

            <input
              className="md-input"
              placeholder={zh ? "B站直播间号 Room ID (仅弹幕桌宠互动)" : "Bilibili Live Room ID (Pet stage only)"}
              value={biliRoomId}
              onChange={(e) => setBiliRoomId(e.target.value)}
            />
            <div style={{ display: "flex", gap: 8 }}>
              <button
                type="button"
                className="md-btn sm primary"
                onClick={async () => {
                  const idNum = Number(biliRoomId);
                  if (!Number.isInteger(idNum) || idNum <= 0) {
                    onStatusMessage(zh ? "请输入有效直播间号" : "Enter a valid room ID");
                    return;
                  }
                  try {
                    await client.startBilibiliLiveWorker(idNum);
                    await loadStatus();
                  } catch (err) {
                    onStatusMessage(err instanceof Error ? err.message : String(err));
                  }
                }}
              >
                {zh ? "连接弹幕剧场" : "Connect Danmaku"}
              </button>
              <button
                type="button"
                className="md-btn sm"
                onClick={async () => {
                  await client.stopBilibiliLiveWorker();
                  await loadStatus();
                }}
              >
                {zh ? "停止" : "Stop"}
              </button>
            </div>
            {status?.bilibiliDmExperimentalNotice && (
              <div className="muted" style={{ fontSize: 11 }}>
                {status.bilibiliDmExperimentalNotice}
              </div>
            )}
          </div>
        </div>
      </div>

      {/* Official Compliant Enterprise Channels: Feishu / Lark & DingTalk */}
      <div className="two-col">
        <div className="card">
          <div className="card-head">
            <h2 className="card-title">{zh ? "飞书官方机器人 (Feishu / Lark)" : "Feishu / Lark Official Bot"}</h2>
            <span className={`md-pill ${status?.feishuConfigured ? "ok" : ""}`}>
              {status?.feishuConfigured ? (zh ? "已配置" : "Configured") : zh ? "未配置" : "Unconfigured"}
            </span>
          </div>
          <div className="muted" style={{ fontSize: 11.5, marginBottom: 8 }}>
            {zh
              ? `事件回调路径: ${cfg?.feishuWebhookPath ?? "/webhook/feishu"}（Event Subscription v2，支持 url_verification 与私聊 p2p 绑定；高危审批仅允许拒绝）`
              : `Callback path: ${cfg?.feishuWebhookPath ?? "/webhook/feishu"} (Event Subscription v2; DM /bind only; high-risk deny-only)`}
          </div>
          <div style={{ display: "flex", flexDirection: "column", gap: 8 }}>
            <input
              className="md-input mono"
              placeholder="Feishu Custom Bot Webhook URL (https://open.feishu.cn/open-apis/bot/v2/hook/...)"
              value={feishuWebhookUrl}
              onChange={(e) => setFeishuWebhookUrl(e.target.value)}
            />
            <input
              className="md-input"
              type="password"
              placeholder={
                cfg?.feishuSecretConfigured
                  ? zh
                    ? "签名密钥 Secret (已加密保存，留空保持不变)"
                    : "Webhook Secret (saved; leave blank to keep)"
                  : zh
                    ? "自定义机器人加签 Secret (HMAC-SHA256，可选)"
                    : "Webhook Signing Secret (HMAC-SHA256, optional)"
              }
              value={feishuWebhookSecret}
              onChange={(e) => setFeishuWebhookSecret(e.target.value)}
            />
            <input
              className="md-input"
              type="password"
              placeholder={
                cfg?.feishuVerificationTokenConfigured
                  ? zh
                    ? "Verification Token (已加密保存，留空保持不变)"
                    : "Verification Token (saved; leave blank to keep)"
                  : zh
                    ? "事件订阅 Verification Token (用于验签回调)"
                    : "Event Subscription Verification Token"
              }
              value={feishuVerificationToken}
              onChange={(e) => setFeishuVerificationToken(e.target.value)}
            />
            <button
              type="button"
              className="md-btn sm primary"
              onClick={async () => {
                try {
                  await client.saveImConfig({
                    feishuWebhookUrl,
                    feishuWebhookSecret: feishuWebhookSecret || undefined,
                    feishuVerificationToken: feishuVerificationToken || undefined,
                  });
                  setFeishuWebhookSecret("");
                  setFeishuVerificationToken("");
                  await loadStatus();
                  onStatusMessage(zh ? "飞书官方通道配置已加密保存" : "Feishu configuration saved");
                } catch (err) {
                  onStatusMessage(err instanceof Error ? err.message : String(err));
                }
              }}
            >
              {zh ? "保存飞书配置" : "Save Feishu Config"}
            </button>
          </div>
        </div>

        <div className="card">
          <div className="card-head">
            <h2 className="card-title">{zh ? "钉钉官方机器人 (DingTalk)" : "DingTalk Official Bot"}</h2>
            <span className={`md-pill ${status?.dingtalkConfigured ? "ok" : ""}`}>
              {status?.dingtalkConfigured ? (zh ? "已配置" : "Configured") : zh ? "未配置" : "Unconfigured"}
            </span>
          </div>
          <div className="muted" style={{ fontSize: 11.5, marginBottom: 8 }}>
            {zh
              ? `回调路径: ${cfg?.dingtalkWebhookPath ?? "/webhook/dingtalk"}（支持 Header timestamp + sign HMAC-SHA256 强验签、私聊 /bind 与高危熔断）`
              : `Callback path: ${cfg?.dingtalkWebhookPath ?? "/webhook/dingtalk"} (enforces HMAC-SHA256 timestamp + sign header verification)`}
          </div>
          <div style={{ display: "flex", flexDirection: "column", gap: 8 }}>
            <input
              className="md-input mono"
              placeholder="DingTalk Robot Webhook URL (https://oapi.dingtalk.com/robot/send?access_token=...)"
              value={dingtalkWebhookUrl}
              onChange={(e) => setDingtalkWebhookUrl(e.target.value)}
            />
            <input
              className="md-input"
              type="password"
              placeholder={
                cfg?.dingtalkSecretConfigured
                  ? zh
                    ? "加签密钥 SEC... (已加密保存，留空保持不变)"
                    : "Signing Secret SEC... (saved; leave blank to keep)"
                  : zh
                    ? "钉钉机器人加签密钥 SEC... (用于双向 HMAC-SHA256)"
                    : "DingTalk Signing Secret SEC... (HMAC-SHA256)"
              }
              value={dingtalkWebhookSecret}
              onChange={(e) => setDingtalkWebhookSecret(e.target.value)}
            />
            <button
              type="button"
              className="md-btn sm primary"
              onClick={async () => {
                try {
                  await client.saveImConfig({
                    dingtalkWebhookUrl,
                    dingtalkWebhookSecret: dingtalkWebhookSecret || undefined,
                  });
                  setDingtalkWebhookSecret("");
                  await loadStatus();
                  onStatusMessage(zh ? "钉钉官方通道配置已加密保存" : "DingTalk configuration saved");
                } catch (err) {
                  onStatusMessage(err instanceof Error ? err.message : String(err));
                }
              }}
            >
              {zh ? "保存钉钉配置" : "Save DingTalk Config"}
            </button>
          </div>
        </div>
      </div>

      {/* Full-Duplex Outbound Push & Ask Card Dispatch */}
      <div className="card">
        <div className="card-head">
          <h2 className="card-title">
            {zh ? "全双工 IM 主动推送与审批下发" : "Full-Duplex Outbound Push & Ask Dispatch"}
          </h2>
          <span className="md-pill ok">DM /bind & Official Webhooks</span>
        </div>
        <div className="form-grid">
          <select
            className="md-select"
            value={pushChannel}
            onChange={(e) =>
              setPushChannel(
                e.target.value as "wecom" | "qq-onebot" | "qq-official" | "feishu" | "dingtalk"
              )
            }
          >
            <option value="wecom">{zh ? "企业微信 (WeCom)" : "WeCom"}</option>
            <option value="feishu">{zh ? "飞书官方 Webhook (Feishu)" : "Feishu Official Webhook"}</option>
            <option value="dingtalk">{zh ? "钉钉官方 Webhook (DingTalk)" : "DingTalk Official Webhook"}</option>
            <option value="qq-onebot">QQ (OneBot v11)</option>
            <option value="qq-official">{zh ? "QQ 官方机器人" : "QQ Official"}</option>
          </select>
          <input
            className="md-input mono"
            placeholder={
              pushChannel === "feishu" || pushChannel === "dingtalk"
                ? zh
                  ? "Webhook 渠道可留空（直接推送至已配置官方机器人）"
                  : "Optional for Webhook channel (pushes to configured bot)"
                : zh
                  ? "接收人 UID / OpenID / QQ号"
                  : "Target External UID / OpenID / QQ"
            }
            value={pushToUser}
            onChange={(e) => setPushToUser(e.target.value)}
          />
        </div>
        {channelBindings.length > 0 && (
          <div className="bot-mention-bar" style={{ marginTop: 8 }}>
            <span className="muted" style={{ fontSize: 11 }}>
              {zh ? "已绑定快捷填充：" : "Quick-fill bound UIDs:"}
            </span>
            {channelBindings.map((b) => (
              <button
                key={b.bindingId}
                type="button"
                className="md-btn sm"
                onClick={() => setPushToUser(b.externalUid)}
              >
                {b.displayName || b.externalUid}
              </button>
            ))}
          </div>
        )}
        <div className="reply-row" style={{ marginTop: 8 }}>
          <input
            className="md-input"
            placeholder={
              zh ? "输入要主动推送的文本通知…" : "Text notification to push…"
            }
            value={pushTextBody}
            onChange={(e) => setPushTextBody(e.target.value)}
          />
          <button
            type="button"
            className="md-btn sm primary"
            disabled={
              pushBusy ||
              (!pushToUser.trim() && pushChannel !== "feishu" && pushChannel !== "dingtalk") ||
              !pushTextBody.trim()
            }
            onClick={async () => {
              setPushBusy(true);
              try {
                await client.pushImText({
                  channel: pushChannel,
                  toUser: pushToUser.trim(),
                  text: pushTextBody.trim(),
                });
                setPushTextBody("");
                onStatusMessage(zh ? `已通过 ${pushChannel} 推送消息` : `Pushed text via ${pushChannel}`);
              } catch (err) {
                onStatusMessage(err instanceof Error ? err.message : String(err));
              } finally {
                setPushBusy(false);
              }
            }}
          >
            {zh ? "发送文本" : "Push Text"}
          </button>
        </div>
        <div className="reply-row" style={{ marginTop: 8 }}>
          <select
            className="md-select"
            value={selectedAsk?.askId ?? ""}
            onChange={(e) => setPushAskId(e.target.value)}
          >
            {asks.length === 0 ? (
              <option value="">{zh ? "当前无待审批 Ask" : "No pending asks"}</option>
            ) : (
              asks.map((a) => (
                <option key={a.askId} value={a.askId}>
                  #{a.fenceToken} [{a.riskLevel}] {a.toolName}: {a.summary.slice(0, 48)}
                </option>
              ))
            )}
          </select>
          <button
            type="button"
            className="md-btn sm primary"
            disabled={
              pushBusy ||
              (!pushToUser.trim() && pushChannel !== "feishu" && pushChannel !== "dingtalk") ||
              !selectedAsk
            }
            onClick={async () => {
              if (!selectedAsk) return;
              setPushBusy(true);
              try {
                await client.pushImAsk({
                  channel: pushChannel,
                  toUser: pushToUser.trim(),
                  askId: selectedAsk.askId,
                });
                onStatusMessage(
                  zh
                    ? `已下发审批卡 #${selectedAsk.fenceToken}`
                    : `Dispatched approval card #${selectedAsk.fenceToken}`
                );
              } catch (err) {
                onStatusMessage(err instanceof Error ? err.message : String(err));
              } finally {
                setPushBusy(false);
              }
            }}
          >
            {zh ? "推送审批卡" : "Push Ask Card"}
          </button>
          {selectedAskHighRisk && (
            <span className="md-pill bad">
              {zh
                ? "rk>=2 高危：IM 仅允许拒绝 (#ft deny)"
                : "rk>=2 High Risk: IM Deny-Only"}
            </span>
          )}
        </div>
      </div>
    </div>
  );
};
