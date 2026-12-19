import React, { useCallback, useEffect, useState } from "react";
import { ComputerUsePanel } from "../components/ComputerUsePanel";
import { PeerDeviceTaskPanel } from "../components/PeerDeviceTaskPanel";
import type {
  MeshPairQrPayload,
  MeshStatusPayload,
  OutboxEntry,
  RemotePeerStatusItem,
  WearableFramePayload,
} from "../lib/apiTypes";
import type { DeckClient } from "../lib/client";
import { fmtRelativeTime } from "../lib/format";
import { t, type Lang } from "../lib/i18n";

interface DevicesPageProps {
  client: DeckClient | null;
  lang: Lang;
  environmentId?: string;
  hostLabel?: string;
  meshStatus: MeshStatusPayload | null;
  meshPeers: RemotePeerStatusItem[];
  wearableFrame: WearableFramePayload | null;
  onRefresh: () => Promise<void>;
  onNotice: (msg: string) => void;
}

function summarizePeerQuotas(quotas: unknown): { provider: string; pct: number | null }[] {
  if (!quotas || typeof quotas !== "object") return [];
  const obj = quotas as Record<string, unknown>;
  const providers = Array.isArray(obj.providers) ? obj.providers : [];
  const out: { provider: string; pct: number | null }[] = [];
  for (const p of providers) {
    if (!p || typeof p !== "object") continue;
    const rec = p as Record<string, unknown>;
    const name = String(rec.name ?? rec.provider ?? "provider");
    const windows = Array.isArray(rec.windows) ? rec.windows : [];
    let minRemaining: number | null = null;
    for (const w of windows) {
      if (!w || typeof w !== "object") continue;
      const pct = (w as Record<string, unknown>).percent;
      if (typeof pct === "number" && Number.isFinite(pct)) {
        const rem = Math.max(0, Math.min(100, 100 - pct));
        minRemaining = minRemaining === null ? rem : Math.min(minRemaining, rem);
      }
    }
    out.push({ provider: name, pct: minRemaining });
  }
  return out;
}

export const DevicesPage: React.FC<DevicesPageProps> = ({
  client,
  lang,
  environmentId,
  hostLabel,
  meshStatus,
  meshPeers,
  wearableFrame,
  onRefresh,
  onNotice,
}) => {
  const zh = lang === "zh";
  const [meshQr, setMeshQr] = useState<MeshPairQrPayload | null>(null);
  const [pairUriInput, setPairUriInput] = useState("");
  const [outbox, setOutbox] = useState<OutboxEntry[]>([]);
  const [loadingOutbox, setLoadingOutbox] = useState(false);
  const [expandedTaskPeers, setExpandedTaskPeers] = useState<Record<string, boolean>>({});

  const loadOutbox = useCallback(async () => {
    if (!client) return;
    setLoadingOutbox(true);
    try {
      const res = await client.listMeshOutbox();
      setOutbox(res.items);
    } catch {
      // Keep empty on older daemon or offline
    } finally {
      setLoadingOutbox(false);
    }
  }, [client]);

  useEffect(() => {
    void loadOutbox();
  }, [loadOutbox]);

  const mdnsPeers = meshStatus?.discovery.mdnsDiscoveredPeers ?? [];
  const routes = meshStatus?.discovery.routes ?? [];

  return (
    <div style={{ display: "grid", gap: 16 }}>
      {/* Authority Separation Banner */}
      <div className="card">
        <div className="card-head">
          <h2 className="card-title">
            {zh
              ? "执行宿主 (Execution Host) vs 控制终端 (Control Client)"
              : "Execution Host vs Control Client Authority"}
          </h2>
          <span className="md-pill ok">mTLS / WSS Pinning</span>
        </div>
        <div className="settings-grid">
          <div className="switch-row">
            <div>
              <div style={{ fontWeight: 600 }}>
                {zh ? "当前桌面节点" : "Local Desktop Node"}
              </div>
              <div className="muted mono" style={{ fontSize: 11 }}>
                {hostLabel || meshStatus?.hostLabel || "local"} ·{" "}
                {environmentId || meshStatus?.environmentId || "—"}
              </div>
            </div>
            <span className="md-pill live">Execution Host</span>
          </div>
          <div className="switch-row">
            <div>
              <div style={{ fontWeight: 600 }}>
                {zh ? "远程配对与移动端/穿戴终端" : "Paired Mesh & Mobile/Wearable Clients"}
              </div>
              <div className="muted" style={{ fontSize: 11 }}>
                {zh
                  ? `${meshPeers.length} 个互联节点 · 移动端为 Control Client · 穿戴 Tier-1 (<512B)`
                  : `${meshPeers.length} paired peer(s) · Mobile Control Client · Wearable Tier-1 (<512B)`}
              </div>
            </div>
            <span className="md-pill purple">Control Client</span>
          </div>
        </div>
      </div>

      {/* Stage 4: Freefall × WinNative Safe Computer-Use Engine */}
      <ComputerUsePanel client={client} lang={lang} onNotice={onNotice} />

      {/* Discovery Routes: Tailscale + mDNS */}
      <div className="card">
        <div className="card-head">
          <h2 className="card-title">
            {zh
              ? "网络发现路由 (Tailscale + mDNS _magpiedeck._tcp.local)"
              : "Discovery Routes (Tailscale + mDNS _magpiedeck._tcp.local)"}
          </h2>
          <div style={{ display: "flex", gap: 6 }}>
            <span className={`md-pill ${meshStatus?.discovery.tailscaleOnline ? "ok" : ""}`}>
              {meshStatus?.discovery.tailscaleOnline ? "Tailscale Online" : "Tailscale Offline"}
            </span>
            <span className="md-pill tabular-nums">
              mDNS: {mdnsPeers.length}
            </span>
          </div>
        </div>

        <div className="settings-grid">
          <div className="session-card">
            <div className="session-top">
              <strong style={{ fontSize: 12 }}>Tailscale Overlay</strong>
              <span className="md-pill mono">
                {meshStatus?.discovery.tailscaleDnsName || "N/A"}
              </span>
            </div>
            <div className="muted mono" style={{ fontSize: 11 }}>
              IPs: {(meshStatus?.discovery.tailscaleSelfIps ?? []).join(", ") || "—"}
            </div>
          </div>

          <div className="session-card">
            <div className="session-top">
              <strong style={{ fontSize: 12 }}>LAN &amp; mDNS Probe</strong>
              <span className="md-pill tabular-nums">{routes.length} routes</span>
            </div>
            <div className="muted mono" style={{ fontSize: 11 }}>
              LAN: {(meshStatus?.discovery.localLanIps ?? []).join(", ") || "—"}
            </div>
            {mdnsPeers.length > 0 && (
              <div className="muted mono" style={{ fontSize: 11 }}>
                mDNS Peers: {mdnsPeers.join(", ")}
              </div>
            )}
          </div>
        </div>

        {routes.length > 0 && (
          <div style={{ display: "flex", gap: 6, flexWrap: "wrap" }}>
            {routes.map((rt) => (
              <span key={`${rt.type}-${rt.url}`} className="md-pill mono">
                [{rt.type}] {rt.url}
                {rt.latencyMs != null ? ` (${rt.latencyMs}ms)` : ""}
              </span>
            ))}
          </div>
        )}
      </div>

      <div className="two-col">
        <div className="card">
          <div className="card-head">
            <h2 className="card-title">{t(lang, "navDevices")}</h2>
            <span className="md-pill tabular-nums">{meshPeers.length} Peers</span>
          </div>

          <div className="switch-row">
            <span>Environment ID</span>
            <span className="mono">{meshStatus?.environmentId ?? environmentId ?? "—"}</span>
          </div>
          <div className="switch-row">
            <span>Pinned TLS SHA-256</span>
            <span className="mono" style={{ fontSize: 10.5 }}>
              {meshStatus?.tlsPinSha256
                ? `${meshStatus.tlsPinSha256.slice(0, 16)}…${meshStatus.tlsPinSha256.slice(-8)}`
                : "—"}
            </span>
          </div>
          <div className="switch-row">
            <span>WSS Mesh Port</span>
            <span className="mono tabular-nums">{meshStatus?.meshPort ?? "—"}</span>
          </div>

          <div style={{ display: "flex", gap: 8, marginTop: 4 }}>
            <button
              type="button"
              className="md-btn sm primary"
              onClick={async () => {
                if (!client) return;
                try {
                  const qr = await client.createMeshPairQr(300);
                  setMeshQr(qr);
                } catch (err) {
                  onNotice(err instanceof Error ? err.message : String(err));
                }
              }}
            >
              {zh ? "生成 #pair 配对二维码" : "Generate #pair QR"}
            </button>
          </div>

          {meshQr && (
            <div className="card">
              <img
                alt="Mesh Pairing QR"
                src={`data:image/svg+xml;utf8,${encodeURIComponent(meshQr.qrSvg)}`}
                style={{ width: 164, height: 164, borderRadius: 8, background: "#fff", padding: 6 }}
              />
              <div className="mono muted" style={{ fontSize: 10.5, wordBreak: "break-all" }}>
                {meshQr.uri}
              </div>
            </div>
          )}

          <div className="reply-row">
            <input
              className="md-input"
              placeholder="Paste peer magpie-deck://pair#pair=... URI…"
              value={pairUriInput}
              onChange={(e) => setPairUriInput(e.target.value)}
            />
            <button
              type="button"
              className="md-btn sm primary"
              onClick={async () => {
                if (!client || !pairUriInput.trim()) return;
                try {
                  await client.pairMeshUri(pairUriInput.trim());
                  setPairUriInput("");
                  await onRefresh();
                } catch (err) {
                  onNotice(err instanceof Error ? err.message : String(err));
                }
              }}
            >
              {zh ? "配对节点" : "Pair Node"}
            </button>
          </div>

          <div className="quota-grid">
            {meshPeers.map((item) => {
              const role = item.snapshot?.authorityRole || "execution-host";
              const isExec = role === "execution-host";
              const isAndroid = role === "android-companion";
              const peerQuotas = summarizePeerQuotas(item.snapshot?.quotas);
              const envId = item.peer.environmentId;
              const panelOpen =
                expandedTaskPeers[envId] ?? (isAndroid || item.connected);
              return (
                <div key={envId} className="session-card">
                  <div className="session-top">
                    <div style={{ display: "flex", alignItems: "center", gap: 6, flexWrap: "wrap" }}>
                      <strong>{item.peer.hostLabel}</strong>
                      <span className={`md-pill ${isExec ? "live" : "purple"}`}>
                        {isAndroid
                          ? "Android Companion"
                          : isExec
                            ? "Execution Host"
                            : "Control Client"}
                      </span>
                    </div>
                    <div style={{ display: "flex", gap: 6 }}>
                      <button
                        type="button"
                        className={`md-btn sm ${panelOpen ? "primary" : ""}`}
                        onClick={() =>
                          setExpandedTaskPeers((prev) => ({ ...prev, [envId]: !panelOpen }))
                        }
                      >
                        {panelOpen
                          ? zh
                            ? "收起控机"
                            : "Hide Tasks"
                          : zh
                            ? "受控任务"
                            : "Device Tasks"}
                      </button>
                      <button
                        type="button"
                        className="md-btn sm danger"
                        onClick={async () => {
                          if (!client) return;
                          try {
                            await client.deleteMeshPeer(envId);
                            await onRefresh();
                          } catch (err) {
                            onNotice(err instanceof Error ? err.message : String(err));
                          }
                        }}
                      >
                        {zh ? "解绑" : "Unpair"}
                      </button>
                    </div>
                  </div>
                  <div className="muted mono" style={{ fontSize: 10.5 }}>
                    {envId} ·{" "}
                    {item.connected ? "WSS Connected" : "Reconnecting"}
                    {item.latencyMs != null ? ` · ${item.latencyMs}ms` : ""}
                    {item.snapshot?.epoch != null
                      ? ` · epoch ${item.snapshot.epoch} seq ${item.snapshot.seq ?? 0}`
                      : ""}
                  </div>
                  {peerQuotas.length > 0 && (
                    <div style={{ display: "flex", gap: 6, flexWrap: "wrap" }}>
                      {peerQuotas.map((pq) => (
                        <span key={pq.provider} className="md-pill tabular-nums">
                          {pq.provider}: {pq.pct === null ? "—" : `${pq.pct.toFixed(0)}%`}
                        </span>
                      ))}
                    </div>
                  )}
                  {panelOpen && (
                    <PeerDeviceTaskPanel
                      client={client}
                      lang={lang}
                      envId={envId}
                      hostLabel={item.peer.hostLabel}
                      connected={item.connected}
                      onNotice={onNotice}
                    />
                  )}
                </div>
              );
            })}
          </div>
        </div>

        <div className="card">
          <div className="card-head">
            <h2 className="card-title">Wearable Bridge (&lt; 512B Frame &amp; Tier-1)</h2>
            <span className="md-pill tabular-nums">
              {wearableFrame ? `${wearableFrame.bytes} / 512 B` : "—"}
            </span>
          </div>
          <div className="switch-row">
            <span>{zh ? "最低剩余额度" : "Lowest Remaining Quota"}</span>
            <span className="mono tabular-nums">
              {wearableFrame?.qMinKnown != null ? `${wearableFrame.qMinKnown}%` : "— (unknown)"}
            </span>
          </div>
          <div className="security-surface" style={{ padding: "10px 12px" }}>
            <div className="host-row">
              <strong>High-Risk Circuit Breaker (rk &gt;= 2)</strong>
              <span className="md-pill bad">403 Enforced (Deny-Only on Wrist)</span>
            </div>
            <div className="muted" style={{ fontSize: 11.5 }}>
              {zh
                ? "手环/手表端遇到 high/critical 风险审批时锁定放行动作，仅允许拒绝或回到桌面端批准。"
                : "Wrist clients lock approval on high/critical asks and only allow Deny."}
            </div>
          </div>
          {wearableFrame && (
            <pre className="ask-pre" style={{ whiteSpace: "pre-wrap", wordBreak: "break-all" }}>
              {wearableFrame.frameJson}
            </pre>
          )}
        </div>
      </div>

      {/* Offline Sync Outbox Table */}
      <div className="card">
        <div className="card-head">
          <div>
            <h2 className="card-title">
              {zh ? "离线同步发件箱 (Offline Sync Outbox)" : "Offline Sync Outbox"}
            </h2>
            <div className="muted" style={{ fontSize: 11.5 }}>
              {zh
                ? "断网期间排队的远程决策与提示指令；重连后按幂等键重放，遇到 409 FENCE_CONFLICT 自动安全丢弃。"
                : "Queued remote actions while offline; replayed idempotently on reconnect and auto-dropped on 409 FENCE_CONFLICT."}
            </div>
          </div>
          <div style={{ display: "flex", gap: 6, alignItems: "center" }}>
            <span className={`md-pill ${outbox.length > 0 ? "warn" : "ok"} tabular-nums`}>
              {outbox.length}
            </span>
            <button
              type="button"
              className="md-btn sm"
              disabled={loadingOutbox || !client}
              onClick={() => void loadOutbox()}
            >
              {loadingOutbox ? "…" : t(lang, "refresh")}
            </button>
          </div>
        </div>

        {outbox.length === 0 ? (
          <div className="empty-box">
            {zh ? "离线发件箱为空，所有 Mesh 同步状态一致。" : "Outbox is empty — all peers synced."}
          </div>
        ) : (
          <div className="table-wrap">
            <table className="md-table">
              <thead>
                <tr>
                  <th>Kind</th>
                  <th>Target Env</th>
                  <th>Fence</th>
                  <th>Attempts</th>
                  <th>Created</th>
                  <th>Error</th>
                  <th />
                </tr>
              </thead>
              <tbody>
                {outbox.map((item) => (
                  <tr key={item.id}>
                    <td>
                      <span className="md-pill live">{item.kind}</span>
                    </td>
                    <td className="mono">{item.targetEnvId}</td>
                    <td className="mono tabular-nums">
                      {item.fenceToken != null ? `#${item.fenceToken}` : "—"}
                    </td>
                    <td className="tabular-nums">{item.attempts}</td>
                    <td className="tabular-nums">{fmtRelativeTime(item.createdAt, lang)}</td>
                    <td className="muted mono">{item.lastError || "—"}</td>
                    <td>
                      <button
                        type="button"
                        className="md-btn sm danger"
                        onClick={async () => {
                          if (!client) return;
                          try {
                            await client.deleteMeshOutboxItem(item.id);
                            await loadOutbox();
                          } catch (err) {
                            onNotice(err instanceof Error ? err.message : String(err));
                          }
                        }}
                      >
                        {zh ? "丢弃" : "Discard"}
                      </button>
                    </td>
                  </tr>
                ))}
              </tbody>
            </table>
          </div>
        )}
      </div>
    </div>
  );
};
