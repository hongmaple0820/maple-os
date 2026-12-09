import React, { useCallback, useEffect, useState } from "react";
import type { ImBindCodePayload, ImStatusPayload } from "../lib/apiTypes";
import type { DeckClient } from "../lib/client";
import type { Lang } from "../lib/i18n";

interface Props {
  client: DeckClient;
  lang: Lang;
  onStatusMessage: (msg: string) => void;
}

export const ImBotPanel: React.FC<Props> = ({ client, lang, onStatusMessage }) => {
  const zh = lang === "zh";
  const [imData, setImData] = useState<ImStatusPayload | null>(null);
  const [bindChannel, setBindChannel] = useState<string>("wecom");
  const [bindChallenge, setBindChallenge] = useState<ImBindCodePayload["challenge"] | null>(null);

  const [wecomCorpId, setWecomCorpId] = useState("");
  const [wecomAgentId, setWecomAgentId] = useState("");
  const [wecomToken, setWecomToken] = useState("");
  const [wecomAesKey, setWecomAesKey] = useState("");
  const [onebotWsUrl, setOnebotWsUrl] = useState("");
  const [onebotAccessToken, setOnebotAccessToken] = useState("");
  const [biliRoomId, setBiliRoomId] = useState("");

  const loadStatus = useCallback(async () => {
    try {
      const res = await client.getImStatus();
      setImData(res);
      setWecomCorpId((prev) => prev || res.config.wecomCorpId || "");
      setWecomAgentId((prev) => prev || (res.config.wecomAgentId ? String(res.config.wecomAgentId) : ""));
      setOnebotWsUrl((prev) => prev || res.config.onebotWsUrl || "");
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
                  });
                  setWecomToken("");
                  setWecomAesKey("");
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
    </div>
  );
};
