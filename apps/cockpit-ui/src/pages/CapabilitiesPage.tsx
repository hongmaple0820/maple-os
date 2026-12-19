import React, { useCallback, useEffect, useState } from "react";
import { EcosystemCenterPanel } from "../components/ecosystem/EcosystemCenterPanel";
import type {
  McpScope,
  McpServerEntry,
  McpTransport,
  PluginAuditEntry,
  SkillEntry,
} from "../contracts/types";
import type { PluginHealth } from "../lib/apiTypes";
import type { DeckClient } from "../lib/client";
import { fmtRelativeTime, injectStrictSlotCsp } from "../lib/format";
import { t, type Lang } from "../lib/i18n";

interface CapabilitiesPageProps {
  client: DeckClient | null;
  lang: Lang;
  plugins: PluginHealth[];
  onOpenPetsCenter?: () => void;
  onRefresh: () => Promise<void>;
  onNotice: (msg: string) => void;
}

type CapTab = "ecosystem" | "skills" | "mcp" | "plugins";

export const CapabilitiesPage: React.FC<CapabilitiesPageProps> = ({
  client,
  lang,
  plugins,
  onOpenPetsCenter,
  onRefresh,
  onNotice,
}) => {
  const zh = lang === "zh";
  const [tab, setTab] = useState<CapTab>("ecosystem");
  const [busy, setBusy] = useState(false);

  // Skills state
  const [skills, setSkills] = useState<SkillEntry[]>([]);
  const [targetDirs, setTargetDirs] = useState<string[]>([]);
  const [selectedTargets, setSelectedTargets] = useState<Record<string, string[]>>({});

  // MCP servers state
  const [mcpServers, setMcpServers] = useState<McpServerEntry[]>([]);
  const [mcpName, setMcpName] = useState("");
  const [mcpTransport, setMcpTransport] = useState<McpTransport>("http_bridge");
  const [mcpCommandOrUrl, setMcpCommandOrUrl] = useState("");
  const [mcpSecret, setMcpSecret] = useState("");
  const [mcpScope, setMcpScope] = useState<McpScope>("global");
  const [lastBridgeSnippet, setLastBridgeSnippet] = useState<string | null>(null);

  // Plugins & Audit state
  const [pluginDirInput, setPluginDirInput] = useState("");
  const [uiSlotHtml, setUiSlotHtml] = useState<{ id: string; title: string; html: string } | null>(
    null
  );
  const [auditLogs, setAuditLogs] = useState<PluginAuditEntry[]>([]);

  const loadCapabilities = useCallback(async () => {
    if (!client) return;
    const [skillsRes, mcpRes, auditRes] = await Promise.all([
      client.listSkills().catch(() => ({ at: 0, skills: [], targetDirs: [] })),
      client.listMcpServers().catch(() => ({ at: 0, servers: [] })),
      client.listPluginAudit().catch(() => ({ at: 0, entries: [] })),
    ]);
    setSkills(skillsRes.skills);
    setTargetDirs(skillsRes.targetDirs);
    setSelectedTargets((prev) => {
      const next = { ...prev };
      for (const s of skillsRes.skills) {
        if (!next[s.id]) {
          next[s.id] = s.syncedTargets.length > 0 ? s.syncedTargets : skillsRes.targetDirs;
        }
      }
      return next;
    });
    setMcpServers(mcpRes.servers);
    setAuditLogs(auditRes.entries.slice().sort((a, b) => b.tsMs - a.tsMs));
  }, [client]);

  useEffect(() => {
    void loadCapabilities();
  }, [loadCapabilities]);

  const handleTogglePlugin = async (id: string, enabled: boolean) => {
    if (!client) return;
    try {
      await client.togglePlugin(id, enabled);
      await onRefresh();
      await loadCapabilities();
    } catch (err) {
      onNotice(err instanceof Error ? err.message : String(err));
    }
  };

  const handleAddMcp = async (e: React.FormEvent) => {
    e.preventDefault();
    if (!client || !mcpName.trim() || !mcpCommandOrUrl.trim()) return;
    setBusy(true);
    try {
      const res = await client.createMcpServer({
        name: mcpName.trim(),
        transport: mcpTransport,
        commandOrUrl: mcpCommandOrUrl.trim(),
        secret: mcpSecret.trim() || undefined,
        scope: mcpScope,
        syncedClients: ["claude", "codex"],
      });
      setMcpName("");
      setMcpCommandOrUrl("");
      setMcpSecret("");
      if (res.zeroSecretBridgeCmd) {
        setLastBridgeSnippet(res.zeroSecretBridgeCmd);
      }
      await loadCapabilities();
    } catch (err) {
      onNotice(err instanceof Error ? err.message : String(err));
    } finally {
      setBusy(false);
    }
  };

  return (
    <div style={{ display: "grid", gap: 16 }}>
      <div className="tab-strip">
        <button
          type="button"
          className={`md-btn sm ${tab === "ecosystem" ? "primary" : ""}`}
          onClick={() => setTab("ecosystem")}
        >
          {zh ? "联邦 · Memloom · 兼容生态" : "Federation · Memloom · Compat"}
        </button>
        <button
          type="button"
          className={`md-btn sm ${tab === "skills" ? "primary" : ""}`}
          onClick={() => setTab("skills")}
        >
          {zh ? `Skills 技能中心 (${skills.length})` : `Skills (${skills.length})`}
        </button>
        <button
          type="button"
          className={`md-btn sm ${tab === "mcp" ? "primary" : ""}`}
          onClick={() => setTab("mcp")}
        >
          {zh ? `MCP Zero-Secret 桥接 (${mcpServers.length})` : `MCP Servers (${mcpServers.length})`}
        </button>
        <button
          type="button"
          className={`md-btn sm ${tab === "plugins" ? "primary" : ""}`}
          onClick={() => setTab("plugins")}
        >
          {zh
            ? `外部插件与审计 (${plugins.length})`
            : `Plugins & Audit (${plugins.length})`}
        </button>
      </div>

      {/* Tab 0: Stage 3 Ecosystem Hub (MCP Federation + ui:// Apps + Memloom + Compat Bridge) */}
      {tab === "ecosystem" && (
        <EcosystemCenterPanel client={client} lang={lang} onNotice={onNotice} />
      )}

      {/* Tab 1: Skills (Discovery-Stub Sync) */}
      {tab === "skills" && (
        <div className="card">
          <div className="card-head">
            <div>
              <h2 className="card-title">
                {zh
                  ? "跨客户端 Skills 发现与 Discovery-Stub Sync"
                  : "Skills Registry & Discovery-Stub Sync"}
              </h2>
              <div className="muted" style={{ fontSize: 11.5 }}>
                {zh
                  ? "扫描各 AI 客户端 SKILL.md 根目录并检测目标漂移，一键同步轻量 Discovery Stub（不拷贝冗余正文）。"
                  : "Scans AI client SKILL.md roots, detects target drift, and writes atomic discovery stubs."}
              </div>
            </div>
            <button type="button" className="md-btn sm" onClick={() => void loadCapabilities()}>
              {t(lang, "refresh")}
            </button>
          </div>

          {targetDirs.length > 0 && (
            <div style={{ display: "flex", gap: 6, flexWrap: "wrap", alignItems: "center" }}>
              <span className="muted" style={{ fontSize: 11 }}>
                {zh ? "探测目录:" : "Target Roots:"}
              </span>
              {targetDirs.map((dir) => (
                <span key={dir} className="md-pill mono">
                  {dir}
                </span>
              ))}
            </div>
          )}

          {skills.length === 0 ? (
            <div className="empty-box">
              {zh
                ? "暂未扫描到 SKILL.md，请确认 ~/.agents/skills 或 ~/.claude/skills 目录存在技能文件。"
                : "No SKILL.md entries discovered across client skill roots."}
            </div>
          ) : (
            <div className="quota-grid">
              {skills.map((sk) => {
                const checkedDirs = selectedTargets[sk.id] ?? [];
                return (
                  <div key={sk.id} className="session-card">
                    <div className="session-top">
                      <div style={{ display: "flex", alignItems: "center", gap: 8, flexWrap: "wrap" }}>
                        <strong>{sk.name || sk.id}</strong>
                        <span className="md-pill mono">v{sk.version || "1.0.0"}</span>
                        {sk.driftedTargets && sk.driftedTargets.length > 0 && (
                          <span className="md-pill warn">
                            Drift ({sk.driftedTargets.length})
                          </span>
                        )}
                      </div>
                      <button
                        type="button"
                        className="md-btn sm primary"
                        disabled={busy || !client || checkedDirs.length === 0}
                        onClick={async () => {
                          if (!client) return;
                          setBusy(true);
                          try {
                            await client.syncSkill(sk.id, checkedDirs);
                            onNotice(
                              zh
                                ? `已同步 ${sk.id} Discovery Stub 到 ${checkedDirs.length} 个目标`
                                : `Synced ${sk.id} stub to ${checkedDirs.length} targets`
                            );
                            await loadCapabilities();
                          } catch (err) {
                            onNotice(err instanceof Error ? err.message : String(err));
                          } finally {
                            setBusy(false);
                          }
                        }}
                      >
                        {zh ? "同步 Discovery Stub" : "Discovery-Stub Sync"}
                      </button>
                    </div>
                    <div style={{ fontSize: 12, color: "var(--fg-2)" }}>{sk.description}</div>
                    <div className="muted mono" style={{ fontSize: 10.5 }}>
                      {sk.sourcePath}
                    </div>
                    <div style={{ display: "flex", gap: 8, flexWrap: "wrap", alignItems: "center" }}>
                      {targetDirs.map((dir) => {
                        const isSynced = sk.syncedTargets.includes(dir);
                        const isChecked = checkedDirs.includes(dir);
                        const shortLabel = dir.split(/[\\/]/).slice(-2).join("/");
                        return (
                          <label
                            key={dir}
                            className={`md-pill ${isSynced ? "ok" : ""}`}
                            style={{ cursor: "pointer" }}
                          >
                            <input
                              type="checkbox"
                              checked={isChecked}
                              onChange={(e) => {
                                setSelectedTargets((prev) => {
                                  const cur = prev[sk.id] ?? [];
                                  const next = e.target.checked
                                    ? Array.from(new Set([...cur, dir]))
                                    : cur.filter((x) => x !== dir);
                                  return { ...prev, [sk.id]: next };
                                });
                              }}
                            />
                            <span className="mono">{shortLabel}</span>
                          </label>
                        );
                      })}
                    </div>
                  </div>
                );
              })}
            </div>
          )}
        </div>
      )}

      {/* Tab 2: MCP Servers (Zero-Secret Bridge) */}
      {tab === "mcp" && (
        <div style={{ display: "grid", gap: 14 }}>
          <form className="card" onSubmit={handleAddMcp}>
            <div className="card-head">
              <div>
                <h2 className="card-title">
                  {zh ? "新增 MCP 服务 (Zero-Secret Bridge)" : "Register MCP Server (Zero-Secret Bridge)"}
                </h2>
                <div className="muted" style={{ fontSize: 11.5 }}>
                  {zh
                    ? "Token/密钥仅持久化于本机隔离保险库 (mcp-secrets.json)，绝不写入任何 Agent CLI 配置文件。"
                    : "Bearer tokens stay strictly in local mcp-secrets.json and are never written to client configs."}
                </div>
              </div>
              <button
                type="submit"
                className="md-btn sm primary"
                disabled={busy || !client || !mcpName.trim() || !mcpCommandOrUrl.trim()}
              >
                {zh ? "注册服务" : "Add Server"}
              </button>
            </div>
            <div className="form-grid">
              <input
                className="md-input"
                placeholder={zh ? "服务名称（如 github-mcp）" : "Server name"}
                value={mcpName}
                onChange={(e) => setMcpName(e.target.value)}
              />
              <select
                className="md-select"
                value={mcpTransport}
                onChange={(e) => setMcpTransport(e.target.value as McpTransport)}
              >
                <option value="http_bridge">HTTP-Bridge (Zero-Secret)</option>
                <option value="stdio">Stdio Command</option>
              </select>
              <select
                className="md-select"
                value={mcpScope}
                onChange={(e) => setMcpScope(e.target.value as McpScope)}
              >
                <option value="global">Global</option>
                <option value="project">Project</option>
              </select>
            </div>
            <div className="form-grid">
              <input
                className="md-input mono"
                placeholder={
                  mcpTransport === "http_bridge"
                    ? "https://mcp.example.com/sse"
                    : "npx -y @modelcontextprotocol/server-filesystem ."
                }
                value={mcpCommandOrUrl}
                onChange={(e) => setMcpCommandOrUrl(e.target.value)}
              />
              <input
                className="md-input"
                type="password"
                placeholder={
                  zh
                    ? "可选 Bearer Secret（仅存本机保险库，零泄露）"
                    : "Optional Bearer Secret (stored locally only)"
                }
                value={mcpSecret}
                onChange={(e) => setMcpSecret(e.target.value)}
              />
            </div>

            {lastBridgeSnippet && (
              <div className="security-surface" style={{ padding: "10px 12px" }}>
                <div className="card-head">
                  <strong style={{ fontSize: 12 }}>
                    {zh ? "安全 Zero-Secret Bridge 启动命令" : "Safe Zero-Secret Bridge Command"}
                  </strong>
                  <span className="md-pill ok">No Raw Secret</span>
                </div>
                <pre className="ask-pre">{lastBridgeSnippet}</pre>
              </div>
            )}
          </form>

          <div className="card">
            <div className="card-head">
              <h2 className="card-title">
                {zh ? "已注册 MCP 服务" : "Registered MCP Servers"} ({mcpServers.length})
              </h2>
            </div>
            {mcpServers.length === 0 ? (
              <div className="empty-box">
                {zh ? "暂未注册 MCP 服务。" : "No MCP servers registered yet."}
              </div>
            ) : (
              <div className="quota-grid">
                {mcpServers.map((srv) => (
                  <div key={srv.id} className="switch-row">
                    <div style={{ minWidth: 0 }}>
                      <div style={{ display: "flex", alignItems: "center", gap: 6, flexWrap: "wrap" }}>
                        <strong>{srv.name}</strong>
                        <span className="md-pill live">{srv.transport}</span>
                        <span className="md-pill">{srv.scope}</span>
                        <span className="md-pill ok">
                          🛡 Zero-Secret Bridge{srv.hasSecret ? " (Key Sealed)" : ""}
                        </span>
                      </div>
                      <div className="muted mono" style={{ fontSize: 11 }}>
                        {srv.id} · {srv.commandOrUrl}
                      </div>
                    </div>
                    <button
                      type="button"
                      className="md-btn sm danger"
                      disabled={busy || !client}
                      onClick={async () => {
                        if (!client) return;
                        setBusy(true);
                        try {
                          await client.deleteMcpServer(srv.id);
                          await loadCapabilities();
                        } catch (err) {
                          onNotice(err instanceof Error ? err.message : String(err));
                        } finally {
                          setBusy(false);
                        }
                      }}
                    >
                      {zh ? "删除" : "Delete"}
                    </button>
                  </div>
                ))}
              </div>
            )}
          </div>
        </div>
      )}

      {/* Tab 3: Plugins, PetPacks & AuditLog */}
      {tab === "plugins" && (
        <>
          <div className="card">
            <div className="card-head">
              <h2 className="card-title">
                {zh ? "插件中心与沙箱槽位" : "Plugin Center & Sandboxed Slots"}
              </h2>
              <span className="md-pill tabular-nums">{plugins.length}</span>
            </div>

            <div className="reply-row">
              <input
                className="md-input"
                placeholder={
                  zh
                    ? "安装外部 stdio-jsonrpc 插件目录（如 examples/external-echo-plugin）…"
                    : "Install external stdio-jsonrpc plugin folder (e.g. examples/external-echo-plugin)…"
                }
                value={pluginDirInput}
                onChange={(e) => setPluginDirInput(e.target.value)}
              />
              <button
                type="button"
                className="md-btn sm primary"
                onClick={async () => {
                  if (!client || !pluginDirInput.trim()) return;
                  try {
                    await client.installExternalPlugin(pluginDirInput.trim());
                    setPluginDirInput("");
                    await onRefresh();
                    await loadCapabilities();
                  } catch (err) {
                    onNotice(err instanceof Error ? err.message : String(err));
                  }
                }}
              >
                {zh ? "安装 RPC 插件" : "Install RPC Plugin"}
              </button>
            </div>

            <div className="plugin-grid">
              {plugins.map((plug) => {
                const isActive = plug.state === "active";
                return (
                  <div key={plug.id} className="switch-row">
                    <div>
                      <div style={{ fontWeight: 600 }}>
                        {lang === "zh" ? plug.manifest.name.zh : plug.manifest.name.en}
                      </div>
                      <div className="muted mono" style={{ fontSize: 11 }}>
                        {plug.id} · {plug.manifest.tier} · v{plug.manifest.version} ·{" "}
                        {(plug.memoryBytesEstimate / 1_000_000).toFixed(1)} MB
                      </div>
                    </div>
                    <div style={{ display: "flex", gap: 6 }}>
                      {plug.manifest.uiSlot && isActive && (
                        <button
                          type="button"
                          className="md-btn sm"
                          onClick={async () => {
                            if (!client) return;
                            try {
                              const html = await client.getPluginUiSlotHtml(plug.id);
                              setUiSlotHtml({
                                id: plug.id,
                                title:
                                  lang === "zh"
                                    ? plug.manifest.uiSlot!.title.zh
                                    : plug.manifest.uiSlot!.title.en,
                                html,
                              });
                            } catch (err) {
                              onNotice(err instanceof Error ? err.message : String(err));
                            }
                          }}
                        >
                          {zh ? "打开面板" : "Open Panel"}
                        </button>
                      )}
                      <button
                        type="button"
                        className={`md-btn sm ${isActive ? "ok" : ""}`}
                        onClick={() => void handleTogglePlugin(plug.id, !isActive)}
                      >
                        {isActive
                          ? "ACTIVE"
                          : typeof plug.state === "string"
                          ? plug.state.toUpperCase()
                          : "FAILED"}
                      </button>
                    </div>
                  </div>
                );
              })}
            </div>

            {uiSlotHtml && (
              <div className="card" style={{ marginTop: 8 }}>
                <div className="card-head">
                  <h3 className="card-title">
                    Sandboxed UI Slot: {uiSlotHtml.title} ({uiSlotHtml.id})
                  </h3>
                  <button
                    type="button"
                    className="md-btn sm"
                    onClick={() => setUiSlotHtml(null)}
                  >
                    {zh ? "关闭" : "Close"}
                  </button>
                </div>
                <iframe
                  title={uiSlotHtml.id}
                  sandbox="allow-scripts"
                  srcDoc={injectStrictSlotCsp(uiSlotHtml.html)}
                  style={{
                    width: "100%",
                    height: 180,
                    border: "1px solid var(--line)",
                    borderRadius: "var(--r-sm)",
                    background: "var(--bg)",
                  }}
                />
              </div>
            )}
          </div>

          {onOpenPetsCenter && (
            <div className="gw-strip">
              <div style={{ display: "flex", alignItems: "center", gap: 8, flexWrap: "wrap" }}>
                <strong style={{ fontSize: 12.5 }}>
                  {zh ? "多桌宠、PetPack v1 与语音运行中心已独立升级" : "Multi-Pet, PetPack v1 & Voice Center Promoted"}
                </strong>
                <span className="muted" style={{ fontSize: 11.5 }}>
                  {zh
                    ? "桌宠衣橱、Agent 角色绑定与快捷键语音对话已迁出插件页，位于工作台专属入口。"
                    : "Pet wardrobe, Agent bindings, and hotkey voice chat now live in the dedicated Workspace tab."}
                </span>
              </div>
              <button type="button" className="md-btn sm primary" onClick={onOpenPetsCenter}>
                {zh ? "前往桌宠与语音中心 →" : "Open Pets & Voice Center →"}
              </button>
            </div>
          )}

          {/* Live Plugin AuditLog Table */}
          <div className="card">
            <div className="card-head">
              <h2 className="card-title">
                {zh ? "插件权限与调用审计日志 (Plugin AuditLog)" : "Live Plugin AuditLog"}
              </h2>
              <div style={{ display: "flex", gap: 6, alignItems: "center" }}>
                <span className="md-pill tabular-nums">{auditLogs.length}</span>
                <button
                  type="button"
                  className="md-btn sm"
                  onClick={() => void loadCapabilities()}
                >
                  {t(lang, "refresh")}
                </button>
              </div>
            </div>
            {auditLogs.length === 0 ? (
              <div className="empty-box">
                {zh ? "暂无插件审计事件" : "No plugin audit entries recorded yet."}
              </div>
            ) : (
              <div className="table-wrap">
                <table className="md-table">
                  <thead>
                    <tr>
                      <th>Time</th>
                      <th>Plugin</th>
                      <th>Method</th>
                      <th>Permission</th>
                      <th>Outcome</th>
                      <th>Detail</th>
                    </tr>
                  </thead>
                  <tbody>
                    {auditLogs.slice(0, 40).map((entry, idx) => (
                      <tr key={`${entry.tsMs}-${entry.pluginId}-${idx}`}>
                        <td className="tabular-nums">{fmtRelativeTime(entry.tsMs, lang)}</td>
                        <td className="mono">{entry.pluginId}</td>
                        <td className="mono">{entry.method}</td>
                        <td className="mono">{entry.permission}</td>
                        <td>
                          <span
                            className={`md-pill ${
                              entry.outcome.toLowerCase().includes("denied") ||
                              entry.outcome.toLowerCase().includes("error")
                                ? "bad"
                                : "ok"
                            }`}
                          >
                            {entry.outcome}
                          </span>
                        </td>
                        <td className="muted mono">{entry.detail}</td>
                      </tr>
                    ))}
                  </tbody>
                </table>
              </div>
            )}
          </div>
        </>
      )}
    </div>
  );
};
