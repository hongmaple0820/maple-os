import React, { useCallback, useEffect, useState } from "react";
import type {
  HudSettings,
  McpScope,
  McpServerEntry,
  McpTransport,
  PluginAuditEntry,
  SkillEntry,
} from "../contracts/types";
import type { InstalledPetPack, PetStageState, PluginHealth } from "../lib/apiTypes";
import type { DeckClient } from "../lib/client";
import { fmtClientLabel, fmtRelativeTime, injectStrictSlotCsp } from "../lib/format";
import { t, type Lang } from "../lib/i18n";
import { PetPackPlayer } from "../stage/PetPackPlayer";
import { PetSvg, WARDROBE_ACCESSORY_OPTIONS } from "../stage/PetSvg";

interface CapabilitiesPageProps {
  client: DeckClient | null;
  lang: Lang;
  plugins: PluginHealth[];
  petPacks: InstalledPetPack[];
  petsState: PetStageState | null | undefined;
  settings: HudSettings | undefined;
  onUpdateSettings: (patch: Partial<HudSettings>) => Promise<void>;
  onRefresh: () => Promise<void>;
  onNotice: (msg: string) => void;
}

type CapTab = "skills" | "mcp" | "plugins";

export const CapabilitiesPage: React.FC<CapabilitiesPageProps> = ({
  client,
  lang,
  plugins,
  petPacks,
  petsState,
  settings,
  onUpdateSettings,
  onRefresh,
  onNotice,
}) => {
  const zh = lang === "zh";
  const [tab, setTab] = useState<CapTab>("skills");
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
  const [packDirInput, setPackDirInput] = useState("");
  const [wardrobePetId, setWardrobePetId] = useState("pip");
  const [summonClient, setSummonClient] = useState("claude");
  const [petBusy, setPetBusy] = useState(false);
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
            ? `插件、PetPack 与审计 (${plugins.length})`
            : `Plugins, PetPacks & Audit (${plugins.length})`}
        </button>
      </div>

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

          <div className="two-col">
            <div className="card">
              <div className="card-head">
                <h2 className="card-title">{zh ? "桌宠衣橱 & 混搭配饰" : "Pet Wardrobe & Dress-Up"}</h2>
                <button
                  type="button"
                  className={`md-btn sm ${petsState?.focusShield ? "warn" : ""}`}
                  onClick={() => {
                    if (!client) return;
                    void client
                      .setFocusShield(!petsState?.focusShield)
                      .then(() => onRefresh())
                      .catch((err) => onNotice(err instanceof Error ? err.message : String(err)));
                  }}
                >
                  {t(lang, "focusShieldLabel")}: {petsState?.focusShield ? "ON" : "OFF"}
                </button>
              </div>

              {(() => {
                const stagePets = petsState?.pets ?? [];
                const activePet =
                  stagePets.find((p) => p.petId === wardrobePetId) ?? stagePets[0];
                const targetId = activePet?.petId ?? "pip";
                const curPetSettings = settings?.pet ?? {
                  enabled: true,
                  skin: "cyber",
                  size: "md",
                  x: -1,
                  y: -1,
                  autoBubble: true,
                  showRing: true,
                  interactive: true,
                  accessories: {},
                  perPetSkin: {},
                };
                const effectiveSkin = curPetSettings.perPetSkin?.[targetId] || curPetSettings.skin || "cyber";
                const activeAccessories = curPetSettings.accessories?.[targetId] ?? [];
                const activePack = effectiveSkin.startsWith("pack:")
                  ? petPacks.find((pk) => pk.manifest.id === effectiveSkin.slice(5))
                  : undefined;

                const updatePetSkin = (sk: string, applyGlobal: boolean) => {
                  const nextPerPet = { ...(curPetSettings.perPetSkin ?? {}) };
                  if (applyGlobal) {
                    delete nextPerPet[targetId];
                    void onUpdateSettings({
                      pet: { ...curPetSettings, skin: sk, perPetSkin: nextPerPet },
                    });
                  } else {
                    nextPerPet[targetId] = sk;
                    void onUpdateSettings({
                      pet: { ...curPetSettings, perPetSkin: nextPerPet },
                    });
                  }
                };

                const toggleAccessory = (accId: string) => {
                  const cur = curPetSettings.accessories?.[targetId] ?? [];
                  const next = cur.includes(accId)
                    ? cur.filter((x) => x !== accId)
                    : [...cur, accId];
                  void onUpdateSettings({
                    pet: {
                      ...curPetSettings,
                      accessories: {
                        ...(curPetSettings.accessories ?? {}),
                        [targetId]: next,
                      },
                    },
                  });
                };

                return (
                  <div style={{ display: "grid", gap: 10 }}>
                    {stagePets.length > 0 && (
                      <div className="field-row">
                        <span>{zh ? "当前装扮目标桌宠" : "Editing Pet"}</span>
                        <select
                          className="md-select"
                          value={targetId}
                          onChange={(e) => setWardrobePetId(e.target.value)}
                        >
                          {stagePets.map((p) => (
                            <option key={p.petId} value={p.petId}>
                              {p.displayName || p.petId} ({p.mood})
                            </option>
                          ))}
                        </select>
                      </div>
                    )}

                    <div style={{ display: "flex", gap: 6, flexWrap: "wrap" }}>
                      {(["cyber", "ink", "spirit", "pixel"] as const).map((sk) => (
                        <button
                          key={sk}
                          type="button"
                          className={`md-btn sm ${effectiveSkin === sk ? "primary" : ""}`}
                          onClick={() => updatePetSkin(sk, targetId === "pip")}
                        >
                          {sk.toUpperCase()}
                        </button>
                      ))}
                    </div>

                    <div style={{ display: "grid", placeItems: "center", padding: 14 }}>
                      {activePack ? (
                        <PetPackPlayer
                          client={client}
                          pack={activePack}
                          mood={activePet?.mood ?? "idle"}
                          playing={!petsState?.focusShield}
                          sizeOverride={128}
                        />
                      ) : (
                        <PetSvg
                          skin={effectiveSkin}
                          mood={activePet?.mood ?? "idle"}
                          size={128}
                          accentHex={activePet?.accentHex}
                          companionTag={targetId}
                          client={activePet?.client ?? "pip"}
                          emote={activePet?.emote}
                          accessories={activeAccessories}
                        />
                      )}
                    </div>

                    <div>
                      <div className="muted" style={{ fontSize: 11.5, marginBottom: 6 }}>
                        {zh ? "混搭穿搭配饰（点击穿脱并持久化）" : "Mix-and-Match Accessories"}
                      </div>
                      <div style={{ display: "flex", gap: 6, flexWrap: "wrap" }}>
                        {WARDROBE_ACCESSORY_OPTIONS.map((opt) => {
                          const on = activeAccessories.includes(opt.id);
                          return (
                            <button
                              key={opt.id}
                              type="button"
                              className={`md-btn sm ${on ? "primary" : ""}`}
                              onClick={() => toggleAccessory(opt.id)}
                            >
                              {zh ? opt.zh : opt.en}
                            </button>
                          );
                        })}
                      </div>
                    </div>
                  </div>
                );
              })()}
            </div>

            <div className="card">
              <div className="card-head">
                <h2 className="card-title">
                  {zh ? "多桌宠互动舞台 & PetPack v1" : "Multi-Pet Stage & PetPack v1"}
                </h2>
                <span className="md-pill tabular-nums">{petsState?.pets.length ?? 0} / 6</span>
              </div>

              {/* Summon Companion Bar */}
              <div className="reply-row" style={{ marginBottom: 8 }}>
                <select
                  className="md-select"
                  value={summonClient}
                  onChange={(e) => setSummonClient(e.target.value)}
                >
                  {["claude", "codex", "gemini", "dsh", "antigravity", "opencode", "qwen", "cursor", "cline"].map(
                    (c) => (
                      <option key={c} value={c}>
                        {fmtClientLabel(c)}
                      </option>
                    )
                  )}
                </select>
                <button
                  type="button"
                  className="md-btn sm primary"
                  disabled={!client || petBusy}
                  onClick={async () => {
                    if (!client) return;
                    setPetBusy(true);
                    try {
                      const res = await client.interactPet({
                        action: "summon",
                        client: summonClient,
                        lang,
                      });
                      if (res.message) onNotice(res.message);
                      await onRefresh();
                    } catch (err) {
                      onNotice(err instanceof Error ? err.message : String(err));
                    } finally {
                      setPetBusy(false);
                    }
                  }}
                >
                  {zh ? "+ 召唤同伴上台" : "+ Summon Companion"}
                </button>
              </div>

              <div className="quota-grid">
                {(petsState?.pets ?? []).map((p) => {
                  const label =
                    p.displayName && p.displayName.trim() !== "羽伴"
                      ? p.displayName
                      : p.petId === "pip"
                      ? "小鹊 · Pip"
                      : fmtClientLabel(p.client || p.petId);
                  const petSkin =
                    settings?.pet.perPetSkin?.[p.petId] || settings?.pet.skin || "cyber";
                  const petAcc = settings?.pet.accessories?.[p.petId] ?? [];
                  const doInteract = async (
                    action: "pet" | "feed" | "play" | "sleep" | "wake" | "dismiss"
                  ) => {
                    if (!client) return;
                    setPetBusy(true);
                    try {
                      const res = await client.interactPet({ petId: p.petId, action, lang });
                      if (res.message) onNotice(res.message);
                      await onRefresh();
                    } catch (err) {
                      onNotice(err instanceof Error ? err.message : String(err));
                    } finally {
                      setPetBusy(false);
                    }
                  };
                  return (
                    <div key={p.petId} className="session-card">
                      <div className="session-top">
                        <div style={{ display: "flex", alignItems: "center", gap: 8 }}>
                          <PetSvg
                            skin={petSkin}
                            mood={p.mood}
                            size={36}
                            accentHex={p.accentHex}
                            companionTag={p.petId}
                            client={p.client}
                            emote={p.emote}
                            accessories={petAcc}
                          />
                          <div>
                            <div style={{ fontWeight: 600, fontSize: 12.5 }}>{label}</div>
                            <div className="muted mono" style={{ fontSize: 10.5 }}>
                              ⚡{p.energy ?? 85}% · ☺{p.happiness ?? 80}% · ♥{p.affection ?? 0}
                            </div>
                          </div>
                        </div>
                        <span className="md-pill">{p.mood}</span>
                      </div>
                      <div style={{ display: "flex", gap: 5, flexWrap: "wrap" }}>
                        <button
                          type="button"
                          className="md-btn sm"
                          disabled={petBusy}
                          onClick={() => void doInteract("pet")}
                        >
                          {zh ? "摸头" : "Pet"}
                        </button>
                        <button
                          type="button"
                          className="md-btn sm"
                          disabled={petBusy}
                          onClick={() => void doInteract("feed")}
                        >
                          {zh ? "投喂" : "Feed"}
                        </button>
                        {(petsState?.pets.length ?? 0) >= 2 && (
                          <button
                            type="button"
                            className="md-btn sm primary"
                            disabled={petBusy}
                            onClick={() => void doInteract("play")}
                          >
                            {zh ? "互动玩耍" : "Play"}
                          </button>
                        )}
                        <button
                          type="button"
                          className="md-btn sm"
                          disabled={petBusy}
                          onClick={() => void doInteract(p.sleepManual ? "wake" : "sleep")}
                        >
                          {p.sleepManual ? (zh ? "唤醒" : "Wake") : zh ? "小憩" : "Sleep"}
                        </button>
                        {p.petId !== "pip" && (
                          <button
                            type="button"
                            className="md-btn sm danger"
                            disabled={petBusy}
                            onClick={() => void doInteract("dismiss")}
                          >
                            {zh ? "遣回" : "Dismiss"}
                          </button>
                        )}
                      </div>
                    </div>
                  );
                })}
              </div>

              <div className="card-head" style={{ marginTop: 8 }}>
                <h3 className="card-title">PetPack v1 ({petPacks.length})</h3>
              </div>
              <div className="reply-row">
                <input
                  className="md-input"
                  placeholder={zh ? "本地 PetPack v1 目录路径…" : "Local PetPack v1 folder path…"}
                  value={packDirInput}
                  onChange={(e) => setPackDirInput(e.target.value)}
                />
                <button
                  type="button"
                  className="md-btn sm primary"
                  onClick={async () => {
                    if (!client || !packDirInput.trim()) return;
                    try {
                      await client.importPetPack(packDirInput.trim());
                      setPackDirInput("");
                      await onRefresh();
                    } catch (err) {
                      onNotice(err instanceof Error ? err.message : String(err));
                    }
                  }}
                >
                  {zh ? "导入包" : "Import Pack"}
                </button>
              </div>
              <div className="quota-grid">
                {petPacks.map((pk) => {
                  const skinVal = `pack:${pk.manifest.id}`;
                  const active = settings?.pet.skin === skinVal;
                  return (
                    <div key={pk.manifest.id} className="switch-row">
                      <div>
                        <div style={{ fontWeight: 600 }}>
                          {lang === "zh" ? pk.manifest.name.zh : pk.manifest.name.en}
                        </div>
                        <div className="muted mono" style={{ fontSize: 10.5 }}>
                          {pk.manifest.id} · {pk.manifest.renderer}
                          {pk.primaryWebm ? ` · ${pk.primaryWebm}` : ""}
                          {pk.primaryMov ? ` · ${pk.primaryMov}` : ""}
                        </div>
                      </div>
                      <div style={{ display: "flex", gap: 6 }}>
                        <button
                          type="button"
                          className={`md-btn sm ${active ? "primary" : ""}`}
                          onClick={() =>
                            void onUpdateSettings({
                              pet: {
                                ...(settings?.pet ?? {
                                  enabled: true,
                                  skin: skinVal,
                                  size: "md",
                                  x: -1,
                                  y: -1,
                                  autoBubble: true,
                                  showRing: true,
                                  interactive: true,
                                  accessories: {},
                                  perPetSkin: {},
                                }),
                                skin: skinVal,
                              },
                            })
                          }
                        >
                          {active ? "Active" : "Use"}
                        </button>
                        <button
                          type="button"
                          className="md-btn sm danger"
                          onClick={async () => {
                            if (!client) return;
                            try {
                              await client.deletePetPack(pk.manifest.id);
                              await onRefresh();
                            } catch (err) {
                              onNotice(err instanceof Error ? err.message : String(err));
                            }
                          }}
                        >
                          Del
                        </button>
                      </div>
                    </div>
                  );
                })}
              </div>
            </div>
          </div>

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
