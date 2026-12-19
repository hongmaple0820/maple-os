import React, { useCallback, useEffect, useState } from "react";
import type {
  DshAgentPackStatus,
  EsmPluginInspection,
  ExternalManifestInfo,
  FederatedUiResource,
  FederationDiscoverPayload,
  MemloomItemView,
  MemloomStatusReport,
} from "../../lib/apiTypes";
import type { DeckClient } from "../../lib/client";
import type { Lang } from "../../lib/i18n";
import { McpAppSandbox } from "../McpAppSandbox";
import { SlideDrawer } from "../SlideDrawer";

interface EcosystemCenterPanelProps {
  client: DeckClient | null;
  lang: Lang;
  onNotice: (msg: string) => void;
}

export const EcosystemCenterPanel: React.FC<EcosystemCenterPanelProps> = ({
  client,
  lang,
  onNotice,
}) => {
  const zh = lang === "zh";
  const [busy, setBusy] = useState(false);

  // 1. MCP Federation & SEP-1865 UI Apps
  const [fedData, setFedData] = useState<FederationDiscoverPayload | null>(null);
  const [activeUiApp, setActiveUiApp] = useState<{
    uri: string;
    name: string;
    html: string;
  } | null>(null);

  // 2. Memloom L0-L3 Bridge
  const [memloom, setMemloom] = useState<MemloomStatusReport | null>(null);
  const [recallQuery, setRecallQuery] = useState("");
  const [recalled, setRecalled] = useState<MemloomItemView[]>([]);
  const [rememberDrawerOpen, setRememberDrawerOpen] = useState(false);
  const [memContent, setMemContent] = useState("");
  const [memImportance, setMemImportance] = useState("high");
  const [memPinned, setMemPinned] = useState(false);

  // 3. Compat Bridge (ESM / dsh-agent-pack / External Manifests)
  const [esmPath, setEsmPath] = useState("");
  const [esmResult, setEsmResult] = useState<EsmPluginInspection | null>(null);
  const [dshStatus, setDshStatus] = useState<DshAgentPackStatus | null>(null);
  const [manifestPath, setManifestPath] = useState("");
  const [manifests, setManifests] = useState<ExternalManifestInfo[]>([]);

  const loadAll = useCallback(async () => {
    if (!client) return;
    const [fedRes, memRes, recallRes, dshRes, manRes] = await Promise.all([
      client.discoverFederatedMcp().catch(() => null),
      client.getMemloomStatus().catch(() => null),
      client.recallMemloom("", 8).catch(() => ({ at: 0, count: 0, items: [] })),
      client.probeDshAgentPack().catch(() => null),
      client.listExternalManifests().catch(() => ({ at: 0, count: 0, manifests: [] })),
    ]);
    if (fedRes) setFedData(fedRes);
    if (memRes) setMemloom(memRes.memloom);
    setRecalled(recallRes.items);
    if (dshRes) setDshStatus(dshRes.dshAgentPack);
    setManifests(manRes.manifests);
  }, [client]);

  useEffect(() => {
    void loadAll();
  }, [loadAll]);

  const handleOpenUiApp = async (app: FederatedUiResource) => {
    if (!client) return;
    setBusy(true);
    try {
      const res = await client.readUiApp(app.uri);
      setActiveUiApp({ uri: app.uri, name: app.name, html: res.html });
    } catch (err) {
      onNotice(err instanceof Error ? err.message : String(err));
    } finally {
      setBusy(false);
    }
  };

  return (
    <div style={{ display: "grid", gap: 14 }} data-testid="ecosystem-center-panel">
      {/* 1. MCP Federation & SEP-1865 UI Apps */}
      <div className="card" data-testid="eco-federation-card">
        <div className="card-head">
          <div>
            <h2 className="card-title">
              {zh ? "MCP 自动联邦挂载 (fed_*) 与 MCP Apps (ui://)" : "MCP Federation & UI Apps"}
            </h2>
            <div className="muted" style={{ fontSize: 11.5 }}>
              {zh
                ? "自动扫描本机 Claude / Gemini / Antigravity / Memloom stdio 配置（密钥全脱敏），按需挂载为 fed_* 工具与 SEP-1865 面板。"
                : "Auto-discovers local stdio MCP configs (secrets redacted) and mounts fed_* tools & ui:// apps."}
            </div>
          </div>
          <button
            type="button"
            className="md-btn sm primary"
            disabled={busy || !client}
            onClick={() => void loadAll()}
          >
            {zh ? "重新扫描发现" : "Rescan"}
          </button>
        </div>

        {(fedData?.servers ?? []).length === 0 ? (
          <div className="empty-box">
            {zh ? "未发现可联邦挂载的 stdio MCP 配置。" : "No stdio MCP servers discovered."}
          </div>
        ) : (
          <div className="quota-grid">
            {(fedData?.servers ?? []).map((srv) => (
              <div key={srv.id} className="session-card" data-testid={`fed-server-${srv.id}`}>
                <div className="session-top">
                  <div style={{ display: "flex", gap: 6, alignItems: "center", flexWrap: "wrap" }}>
                    <strong>{srv.name}</strong>
                    <span className="md-pill mono">{srv.source}</span>
                    <span className={`md-pill ${srv.mounted ? "ok" : ""}`}>
                      {srv.mounted ? `${srv.prefix}* (${srv.toolCount})` : zh ? "未挂载" : "idle"}
                    </span>
                  </div>
                  <button
                    type="button"
                    className={`md-btn sm ${srv.mounted ? "danger" : "primary"}`}
                    disabled={busy || !client}
                    onClick={async () => {
                      if (!client) return;
                      setBusy(true);
                      try {
                        if (srv.mounted) {
                          await client.unmountFederatedMcp(srv.id);
                        } else {
                          await client.mountFederatedMcp(srv.id);
                        }
                        await loadAll();
                      } catch (err) {
                        onNotice(err instanceof Error ? err.message : String(err));
                      } finally {
                        setBusy(false);
                      }
                    }}
                  >
                    {srv.mounted ? (zh ? "卸载" : "Unmount") : zh ? "挂载" : "Mount"}
                  </button>
                </div>
                <div className="muted mono" style={{ fontSize: 11 }}>
                  {srv.command} {srv.argsPreview.join(" ")} · envKeys:{srv.envKeyCount}
                </div>
              </div>
            ))}
          </div>
        )}

        {(fedData?.uiResources ?? []).length > 0 && (
          <div style={{ display: "flex", gap: 8, flexWrap: "wrap", alignItems: "center", marginTop: 4 }}>
            <span className="muted" style={{ fontSize: 11.5, fontWeight: 600 }}>
              {zh ? "已发现 SEP-1865 面板：" : "MCP Apps (ui://):"}
            </span>
            {(fedData?.uiResources ?? []).map((app) => (
              <button
                key={app.uri}
                type="button"
                className="md-btn sm primary"
                data-testid={`open-ui-app-${app.uri}`}
                disabled={busy}
                onClick={() => void handleOpenUiApp(app)}
              >
                {app.name} ({app.uri}) ↗
              </button>
            ))}
          </div>
        )}
      </div>

      {/* 2. Native Memloom L0-L3 Memory Bridge */}
      <div className="card" data-testid="eco-memloom-card">
        <div className="card-head">
          <div>
            <h2 className="card-title">
              {zh ? "Memloom L0–L3 分层记忆桥与 Anti-Rot 2.0" : "Memloom L0–L3 Memory Bridge"}
            </h2>
            <div className="muted mono" style={{ fontSize: 11 }}>
              {memloom?.detected
                ? `${memloom.rootDir} · L0:${memloom.l0Count} · L1:${memloom.l1Count} · Vault L2:${memloom.l2VaultDocs} · Cold L3:${memloom.l3ArchivedDocs}`
                : zh
                  ? "未探测到本机 ~/.mnemon 或 ~/.memloom，写入记忆后将自动初始化"
                  : "No ~/.mnemon or ~/.memloom found yet"}
            </div>
          </div>
          <div style={{ display: "flex", gap: 6 }}>
            <button
              type="button"
              className="md-btn sm primary"
              onClick={() => setRememberDrawerOpen(true)}
            >
              {zh ? "+ 写入记忆" : "+ Remember"}
            </button>
          </div>
        </div>

        <form
          className="reply-row"
          onSubmit={async (e) => {
            e.preventDefault();
            if (!client) return;
            const res = await client.recallMemloom(recallQuery, 12);
            setRecalled(res.items);
          }}
        >
          <input
            className="md-input"
            aria-label={zh ? "检索 Memloom 记忆" : "Search Memloom memory"}
            placeholder={zh ? "输入关键词做 L0–L2 混合召回（支持中英文双字分词）…" : "Recall L0–L2 memories…"}
            value={recallQuery}
            onChange={(e) => setRecallQuery(e.target.value)}
          />
          <button type="submit" className="md-btn sm primary">
            {zh ? "召回" : "Recall"}
          </button>
        </form>

        <div className="quota-grid" style={{ maxHeight: 240, overflowY: "auto" }}>
          {recalled.length === 0 ? (
            <div className="empty-box">{zh ? "暂无命中记忆条目。" : "No recalled memory items."}</div>
          ) : (
            recalled.map((it, idx) => (
              <div key={`${it.tier}-${idx}`} className="session-card">
                <div className="session-top">
                  <div style={{ display: "flex", gap: 6, alignItems: "center" }}>
                    <span className={`md-pill ${it.tier === "L0" ? "warn" : "ok"} mono`}>
                      {it.tier}
                    </span>
                    <span className="md-pill mono">{it.source}</span>
                    <span className="muted mono" style={{ fontSize: 10.5 }}>
                      score:{it.score.toFixed(1)}
                    </span>
                  </div>
                  {it.pinned && <span className="md-pill ok">PINNED</span>}
                </div>
                <div style={{ fontSize: 12, lineHeight: 1.5 }}>{it.content.slice(0, 220)}</div>
              </div>
            ))
          )}
        </div>
      </div>

      {/* 3. Multi-Ecosystem Compatibility Bridge: OpenCode/Magpie v1 ESM + dsh-agent-pack + Hooks */}
      <div className="card" data-testid="eco-compat-card">
        <div className="card-head">
          <div>
            <h2 className="card-title">
              {zh
                ? "多生态零重写兼容桥（magpie-nest ESM · dsh-agent-pack · 外部插件 Hooks）"
                : "Multi-Ecosystem Compat Bridge (ESM · dsh-agent-pack · Hooks)"}
            </h2>
            <div className="muted mono" style={{ fontSize: 11 }}>
              dsh-agent-pack: {dshStatus?.daemonOnline ? `ONLINE (${dshStatus.daemonUrl})` : "offline"} ·{" "}
              {zh ? `已加载外部 Hook 清单 ${manifests.length}` : `Loaded manifests: ${manifests.length}`}
            </div>
          </div>
        </div>

        <div className="form-grid">
          <div className="reply-row">
            <input
              className="md-input mono"
              aria-label={zh ? "ESM 插件目录路径" : "ESM plugin dir"}
              placeholder={zh ? "OpenCode/Magpie v1 ESM 插件目录（如 magpie-nest）" : "ESM plugin dir"}
              value={esmPath}
              onChange={(e) => setEsmPath(e.target.value)}
            />
            <button
              type="button"
              className="md-btn sm"
              disabled={busy || !client || !esmPath.trim()}
              onClick={async () => {
                if (!client) return;
                setBusy(true);
                try {
                  const res = await client.inspectEsmPlugin(esmPath.trim());
                  setEsmResult(res.inspection);
                  onNotice(
                    zh
                      ? `已解析 ESM 插件 ${res.inspection.packageName}：${res.inspection.channels.length} 条渠道`
                      : `Inspected ${res.inspection.packageName}: ${res.inspection.channels.length} channels`
                  );
                } catch (err) {
                  onNotice(err instanceof Error ? err.message : String(err));
                } finally {
                  setBusy(false);
                }
              }}
            >
              {zh ? "探测 ESM" : "Inspect ESM"}
            </button>
          </div>

          <div className="reply-row">
            <input
              className="md-input mono"
              aria-label={zh ? "外部插件目录路径" : "External manifest plugin dir"}
              placeholder={zh ? "Claude/ZCode/Antigravity 插件目录" : "External manifest plugin dir"}
              value={manifestPath}
              onChange={(e) => setManifestPath(e.target.value)}
            />
            <button
              type="button"
              className="md-btn sm"
              disabled={busy || !client || !manifestPath.trim()}
              onClick={async () => {
                if (!client) return;
                setBusy(true);
                try {
                  const res = await client.loadExternalManifest(manifestPath.trim());
                  onNotice(`Loaded ${res.manifest.format}: ${res.manifest.pluginId}`);
                  setManifestPath("");
                  await loadAll();
                } catch (err) {
                  onNotice(err instanceof Error ? err.message : String(err));
                } finally {
                  setBusy(false);
                }
              }}
            >
              {zh ? "挂载 Hooks" : "Load Hooks"}
            </button>
          </div>
        </div>

        {esmResult && (
          <div className="session-card" style={{ marginTop: 6 }} data-testid="esm-inspection-result">
            <div className="session-top">
              <strong className="mono">
                {esmResult.packageName} v{esmResult.version}
              </strong>
              <span className="md-pill ok">{esmResult.channels.length} channels</span>
            </div>
            <div style={{ display: "flex", gap: 6, flexWrap: "wrap", marginTop: 4 }}>
              {esmResult.channels.slice(0, 14).map((c) => (
                <span key={c.providerId} className="md-pill mono" style={{ fontSize: 10.5 }}>
                  {c.providerId} ({c.modelCount})
                </span>
              ))}
            </div>
          </div>
        )}
      </div>

      {/* Right SlideDrawer for SEP-1865 MCP App Sandboxed Renderer */}
      <SlideDrawer
        open={Boolean(activeUiApp)}
        onClose={() => setActiveUiApp(null)}
        width={680}
        title={activeUiApp?.name ?? "MCP App"}
        subtitle={activeUiApp?.uri}
        testId="drawer-mcp-app"
      >
        {activeUiApp && (
          <McpAppSandbox
            client={client}
            uri={activeUiApp.uri}
            title={activeUiApp.name}
            html={activeUiApp.html}
            onNotice={onNotice}
          />
        )}
      </SlideDrawer>

      {/* Right SlideDrawer for Writing to Memloom */}
      <SlideDrawer
        open={rememberDrawerOpen}
        onClose={() => setRememberDrawerOpen(false)}
        title={zh ? "写入 Memloom L0–L3 持久记忆" : "Save to Memloom Memory"}
        subtitle={zh ? "原子写入 runtime/memories.json，所有 Agent 自动共享" : "Atomic v1 runtime/memories.json"}
        testId="drawer-memloom-remember"
      >
        <form
          style={{ display: "grid", gap: 10 }}
          onSubmit={async (e) => {
            e.preventDefault();
            if (!client || !memContent.trim()) return;
            setBusy(true);
            try {
              await client.rememberMemloom({
                content: memContent.trim(),
                target: memPinned ? "user" : "memory",
                importance: memImportance,
                pinned: memPinned,
              });
              setMemContent("");
              setRememberDrawerOpen(false);
              await loadAll();
              onNotice(zh ? "已原子写入 Memloom 记忆库" : "Saved to Memloom");
            } catch (err) {
              onNotice(err instanceof Error ? err.message : String(err));
            } finally {
              setBusy(false);
            }
          }}
        >
          <textarea
            className="md-textarea"
            rows={4}
            placeholder={zh ? "输入规范红线、架构决策或项目知识…" : "Enter memory content…"}
            value={memContent}
            onChange={(e) => setMemContent(e.target.value)}
          />
          <select
            className="md-select"
            value={memImportance}
            onChange={(e) => setMemImportance(e.target.value)}
          >
            <option value="critical">L0 · critical</option>
            <option value="high">L1 · high</option>
            <option value="normal">L2 · normal</option>
          </select>
          <label className="switch-row">
            <span>{zh ? "置顶为 L0 核心红线 (Pinned)" : "Pin to L0 Core"}</span>
            <input
              type="checkbox"
              checked={memPinned}
              onChange={(e) => setMemPinned(e.target.checked)}
            />
          </label>
          <button type="submit" className="md-btn primary" disabled={busy || !memContent.trim()}>
            {zh ? "写入 Memloom" : "Commit Memory"}
          </button>
        </form>
      </SlideDrawer>
    </div>
  );
};
