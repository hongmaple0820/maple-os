import React from "react";
import { GatewayPolicyCard } from "../components/GatewayPolicyCard";
import { ImBotPanel } from "../components/ImBotPanel";
import type {
  AgentDefinitionRecord,
  AgentInstanceRecord,
  HudSettings,
  LlmProviderRecord,
  ProjectRecord,
  RunSnapshot,
} from "../contracts/types";
import type {
  GatewayStatusPayload,
  HudSnapshotPayload,
  InstalledPetPack,
  InstalledRuntimeInfo,
  ModelCatalogGroup,
  PluginHealth,
  ScannedSessionItem,
} from "../lib/apiTypes";
import type { DeckClient } from "../lib/client";
import type { Lang } from "../lib/i18n";
import { AgentsPage } from "../pages/AgentsPage";
import { CapabilitiesPage } from "../pages/CapabilitiesPage";
import { PetVoiceCenterPage, type VoiceWakeSignal } from "../pages/PetVoiceCenterPage";
import type { EcosystemSubTab } from "../state/workspaceStore";

interface EcosystemDomainProps {
  client: DeckClient | null;
  lang: Lang;
  subTab: EcosystemSubTab;
  onChangeSubTab: (sub: EcosystemSubTab) => void;
  snapshot: HudSnapshotPayload | null;
  settings: HudSettings | undefined;
  projects: ProjectRecord[];
  sessions: ScannedSessionItem[];
  agentInstances: AgentInstanceRecord[];
  agentDefinitions: AgentDefinitionRecord[];
  collabRuns: RunSnapshot[];
  installedRuntimes: InstalledRuntimeInfo[];
  modelCatalog: ModelCatalogGroup[];
  llmProviders: LlmProviderRecord[];
  gatewayStatus: GatewayStatusPayload | null;
  plugins: PluginHealth[];
  petPacks: InstalledPetPack[];
  voiceWakeSignal: VoiceWakeSignal | null;
  onUpdateSettings: (patch: Partial<HudSettings>) => Promise<void>;
  onRefresh: () => Promise<void>;
  onNotice: (msg: string) => void;
}

export const EcosystemDomain: React.FC<EcosystemDomainProps> = ({
  client,
  lang,
  subTab,
  onChangeSubTab,
  snapshot,
  settings,
  projects,
  sessions,
  agentInstances,
  agentDefinitions,
  collabRuns,
  installedRuntimes,
  modelCatalog,
  llmProviders,
  gatewayStatus,
  plugins,
  petPacks,
  voiceWakeSignal,
  onUpdateSettings,
  onRefresh,
  onNotice,
}) => {
  const zh = lang === "zh";

  const items: { id: EcosystemSubTab; label: string; desc: string; count?: number }[] = [
    {
      id: "runtimes",
      label: zh ? "Agent 运行时与定义" : "Agent Runtimes",
      desc: zh ? "CLI 探测、实例托管与角色模板" : "CLI detection, instances & templates",
      count: installedRuntimes.filter((r) => r.installed).length || undefined,
    },
    {
      id: "gateway",
      label: zh ? "MCP 网关与外部授权" : "MCP Gateway",
      desc: zh ? "本机联邦挂载与外部 Agent 权限边界" : "Scoped external MCP & permissions",
      count: gatewayStatus?.exposedToolCount || undefined,
    },
    {
      id: "im",
      label: zh ? "外部 IM 消息渠道" : "IM Channels",
      desc: zh ? "企微、飞书、钉钉、QQ 与弹幕联动" : "WeCom, Feishu, DingTalk & QQ",
    },
    {
      id: "pets",
      label: zh ? "多桌宠与离线语音" : "Pets & Voice",
      desc: zh ? "角色绑定、装扮、Whisper/Piper 语音" : "Bindings, wardrobe & offline voice",
      count: snapshot?.pets?.pets.length || undefined,
    },
    {
      id: "plugins",
      label: zh ? "Skills、联邦与插件" : "Skills & Plugins",
      desc: zh ? "跨平台插件兼容、Memloom 与审计" : "Cross-platform plugins & skills",
      count: plugins.length || undefined,
    },
  ];

  return (
    <div className="eco-domain-shell" data-testid="ecosystem-domain-shell">
      <aside className="eco-domain-nav" aria-label="Ecosystem Categories">
        {items.map((it) => (
          <button
            key={it.id}
            type="button"
            className={`eco-nav-btn${subTab === it.id ? " active" : ""}`}
            onClick={() => onChangeSubTab(it.id)}
          >
            <div className="eco-nav-row">
              <span className="eco-nav-title">{it.label}</span>
              {it.count !== undefined && (
                <span className="md-pill tabular-nums">{it.count}</span>
              )}
            </div>
            <div className="eco-nav-desc">{it.desc}</div>
          </button>
        ))}
      </aside>

      <div className="eco-domain-content">
        {subTab === "runtimes" && (
          <AgentsPage
            client={client}
            lang={lang}
            snapshot={snapshot}
            projects={projects}
            instances={agentInstances}
            definitions={agentDefinitions}
            collabRuns={collabRuns}
            installedRuntimes={installedRuntimes}
            modelCatalog={modelCatalog}
            llmProviders={llmProviders}
            initialTab="instances"
            onRefreshAgents={onRefresh}
            onNotice={onNotice}
          />
        )}

        {subTab === "gateway" && (
          <GatewayPolicyCard
            client={client}
            lang={lang}
            gatewayStatus={gatewayStatus}
            onRefresh={onRefresh}
            onNotice={onNotice}
          />
        )}

        {subTab === "im" &&
          (client ? (
            <ImBotPanel
              client={client}
              lang={lang}
              asks={snapshot?.asks ?? []}
              onStatusMessage={onNotice}
            />
          ) : (
            <div className="empty-box">
              {zh ? "等待守护进程连接后管理 IM 渠道…" : "Waiting for daemon connection to manage IM channels…"}
            </div>
          ))}

        {subTab === "pets" && (
          <PetVoiceCenterPage
            client={client}
            lang={lang}
            petsState={snapshot?.pets}
            petPacks={petPacks}
            settings={settings}
            agentDefinitions={agentDefinitions}
            llmProviders={llmProviders}
            sessions={sessions}
            projects={projects}
            voiceWakeSignal={voiceWakeSignal}
            onUpdateSettings={onUpdateSettings}
            onRefresh={onRefresh}
            onNotice={onNotice}
          />
        )}

        {subTab === "plugins" && (
          <CapabilitiesPage
            client={client}
            lang={lang}
            plugins={plugins}
            onOpenPetsCenter={() => onChangeSubTab("pets")}
            onRefresh={onRefresh}
            onNotice={onNotice}
          />
        )}
      </div>
    </div>
  );
};
