use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::Path;
use std::time::UNIX_EPOCH;

use chrono::DateTime;
use serde_json::Value;

use crate::{DetectedAgent, ScanConfig, ACTIVE_RECENT_MS};

pub struct AgentCatalogSpec {
    pub id: &'static str,
    pub name: &'static str,
    pub dirs: &'static [&'static str],
    pub has_scanner: bool,
}

/// Complete 108-agent static catalog aligned 1:1 with `magpie-hud/lib/agents.mjs`.
pub const AGENT_CATALOG: &[AgentCatalogSpec] = &[
    AgentCatalogSpec { id: "claude", name: "Claude Code", dirs: &[".claude"], has_scanner: true },
    AgentCatalogSpec { id: "claude-desktop", name: "Claude Desktop", dirs: &["AppData/Local/Claude", "AppData/Roaming/Claude", "Library/Application Support/Claude", ".config/Claude"], has_scanner: false },
    AgentCatalogSpec { id: "claude-science", name: "Claude Science", dirs: &[".claude-science"], has_scanner: false },
    AgentCatalogSpec { id: "claude#mem", name: "Claude Code · mem", dirs: &[".claude-mem"], has_scanner: false },
    AgentCatalogSpec { id: "codex", name: "Codex", dirs: &[".codex"], has_scanner: true },
    AgentCatalogSpec { id: "dsh", name: "DeepSeek Harness", dirs: &[".dsh"], has_scanner: true },
    AgentCatalogSpec { id: "gemini", name: "Gemini CLI", dirs: &[".gemini/settings.json", ".gemini/tmp", ".gemini"], has_scanner: true },
    AgentCatalogSpec { id: "antigravity", name: "Antigravity", dirs: &[".antigravity", ".gemini/antigravity"], has_scanner: true },
    AgentCatalogSpec { id: "agy", name: "Antigravity CLI", dirs: &[".gemini/antigravity-cli"], has_scanner: false },
    AgentCatalogSpec { id: "opencode", name: "OpenCode", dirs: &[".config/opencode", ".local/share/opencode", ".opencode", "AppData/Roaming/opencode"], has_scanner: true },
    AgentCatalogSpec { id: "openchamber", name: "OpenChamber", dirs: &[".config/openchamber", ".openchamber"], has_scanner: false },
    AgentCatalogSpec { id: "mimocode", name: "MiMo Code", dirs: &[".config/mimocode", ".local/share/mimocode", ".mimocode"], has_scanner: true },
    AgentCatalogSpec { id: "kilo", name: "Kilo Code", dirs: &[".config/kilo", ".local/share/kilo", ".kilocode"], has_scanner: true },
    AgentCatalogSpec { id: "qwen", name: "Qwen Code", dirs: &[".qwen"], has_scanner: true },
    AgentCatalogSpec { id: "kimi", name: "Kimi Code", dirs: &[".kimi", ".kimi-code"], has_scanner: true },
    AgentCatalogSpec { id: "kimi-code-desktop", name: "Kimi Code Desktop", dirs: &[".kimi-desktop", "AppData/Roaming/Kimi", "Library/Application Support/Kimi"], has_scanner: false },
    AgentCatalogSpec { id: "workbuddy", name: "WorkBuddy", dirs: &[".workbuddy"], has_scanner: true },
    AgentCatalogSpec { id: "workbuddy-ai", name: "WorkBuddy AI", dirs: &[".workbuddy-ai"], has_scanner: true },
    AgentCatalogSpec { id: "codebuddy", name: "CodeBuddy", dirs: &[".codebuddy"], has_scanner: true },
    AgentCatalogSpec { id: "zcode", name: "ZCode", dirs: &[".zcode"], has_scanner: true },
    AgentCatalogSpec { id: "grok", name: "Grok Build", dirs: &[".grok"], has_scanner: false },
    AgentCatalogSpec { id: "grok-app", name: "Grok App", dirs: &[".grok-app", "AppData/Roaming/Grok", "Library/Application Support/Grok"], has_scanner: false },
    AgentCatalogSpec { id: "openclaw", name: "OpenClaw", dirs: &[".openclaw", ".clawdbot"], has_scanner: true },
    AgentCatalogSpec { id: "pi", name: "Pi", dirs: &[".pi/agent", ".pi"], has_scanner: true },
    AgentCatalogSpec { id: "omp", name: "omp", dirs: &[".omp/agent", ".omp"], has_scanner: true },
    AgentCatalogSpec { id: "omo", name: "OmO", dirs: &[".config/omo", ".omo"], has_scanner: false },
    AgentCatalogSpec { id: "goose", name: "Goose", dirs: &[".config/goose", ".local/share/goose", "AppData/Roaming/Block/goose", ".goose"], has_scanner: true },
    AgentCatalogSpec { id: "hermes", name: "Hermes Agent", dirs: &[".hermes"], has_scanner: true },
    AgentCatalogSpec { id: "droid", name: "Droid", dirs: &[".factory", ".droid"], has_scanner: true },
    AgentCatalogSpec { id: "cline", name: "Cline", dirs: &[".cline", "Documents/Cline", "AppData/Roaming/Code/User/globalStorage/saoudrizwan.claude-dev", "Library/Application Support/Code/User/globalStorage/saoudrizwan.claude-dev"], has_scanner: true },
    AgentCatalogSpec { id: "roo", name: "Roo Code", dirs: &[".roo", "AppData/Roaming/Code/User/globalStorage/rooveterinaryinc.roo-cline", "Library/Application Support/Code/User/globalStorage/rooveterinaryinc.roo-cline"], has_scanner: true },
    AgentCatalogSpec { id: "qoder", name: "Qoder", dirs: &[".qoder", "AppData/Roaming/Qoder", "Library/Application Support/Qoder"], has_scanner: true },
    AgentCatalogSpec { id: "qoder-cn", name: "Qoder CN", dirs: &[".qoder-cn", "AppData/Roaming/QoderCN", "Library/Application Support/QoderCN"], has_scanner: true },
    AgentCatalogSpec { id: "trae", name: "TRAE", dirs: &[".trae", "AppData/Roaming/Trae", "AppData/Roaming/TRAE", "Library/Application Support/Trae"], has_scanner: false },
    AgentCatalogSpec { id: "trae-cn", name: "TRAE CN", dirs: &[".trae-cn", "AppData/Roaming/Trae CN", "Library/Application Support/Trae CN"], has_scanner: false },
    AgentCatalogSpec { id: "devin", name: "Devin", dirs: &[".devin", ".local/share/devin", ".config/devin"], has_scanner: true },
    AgentCatalogSpec { id: "copilot", name: "Copilot CLI", dirs: &[".copilot", ".config/github-copilot"], has_scanner: true },
    AgentCatalogSpec { id: "copilot-jetbrains", name: "Copilot (JetBrains)", dirs: &[".config/github-copilot/intellij", "AppData/Local/github-copilot"], has_scanner: false },
    AgentCatalogSpec { id: "cursor", name: "Cursor CLI", dirs: &[".cursor", "AppData/Roaming/Cursor", "Library/Application Support/Cursor"], has_scanner: true },
    AgentCatalogSpec { id: "cursor-local", name: "Cursor Private Inference", dirs: &[".cursor-local"], has_scanner: false },
    AgentCatalogSpec { id: "vscode", name: "VS Code", dirs: &["AppData/Roaming/Code/User", "Library/Application Support/Code/User", ".config/Code/User"], has_scanner: false },
    AgentCatalogSpec { id: "vscode-insiders", name: "VS Code Insiders", dirs: &["AppData/Roaming/Code - Insiders/User", "Library/Application Support/Code - Insiders/User", ".config/Code - Insiders/User"], has_scanner: false },
    AgentCatalogSpec { id: "vscodium", name: "VSCodium", dirs: &["AppData/Roaming/VSCodium/User", "Library/Application Support/VSCodium/User", ".config/VSCodium/User"], has_scanner: false },
    AgentCatalogSpec { id: "zed", name: "Zed", dirs: &[".config/zed", ".zed", "AppData/Roaming/Zed", "Library/Application Support/Zed"], has_scanner: false },
    AgentCatalogSpec { id: "windsurf", name: "Windsurf", dirs: &[".codeium/windsurf", ".windsurf", "AppData/Roaming/Windsurf", "Library/Application Support/Windsurf"], has_scanner: false },
    AgentCatalogSpec { id: "deveco", name: "DevEco Code", dirs: &[".deveco", ".config/deveco"], has_scanner: false },
    AgentCatalogSpec { id: "air", name: "JetBrains Air", dirs: &[".config/jetbrains-air", ".jetbrains-air"], has_scanner: false },
    AgentCatalogSpec { id: "air-ide", name: "Air (JetBrains IDEs)", dirs: &[".config/air-ide", ".air-ide"], has_scanner: false },
    AgentCatalogSpec { id: "obsidian", name: "Obsidian", dirs: &["AppData/Roaming/obsidian", "Library/Application Support/obsidian", ".config/obsidian"], has_scanner: false },
    AgentCatalogSpec { id: "cherrystudio", name: "Cherry Studio", dirs: &["AppData/Roaming/CherryStudio", "Library/Application Support/CherryStudio", ".config/CherryStudio"], has_scanner: false },
    AgentCatalogSpec { id: "raycast", name: "Raycast", dirs: &["Library/Application Support/com.raycast.macos", ".config/raycast"], has_scanner: false },
    AgentCatalogSpec { id: "astrbot", name: "AstrBot", dirs: &[".astrbot"], has_scanner: false },
    AgentCatalogSpec { id: "jcode", name: "jcode", dirs: &[".jcode"], has_scanner: false },
    AgentCatalogSpec { id: "t3code", name: "T3 Code", dirs: &[".t3"], has_scanner: false },
    AgentCatalogSpec { id: "crush", name: "Crush", dirs: &[".config/crush", ".crush"], has_scanner: false },
    AgentCatalogSpec { id: "dim", name: "Dim", dirs: &[".dim", ".config/dim"], has_scanner: false },
    AgentCatalogSpec { id: "stepcode", name: "StepCode", dirs: &[".stepcode", ".config/stepcode"], has_scanner: false },
    AgentCatalogSpec { id: "mothx", name: "MothX", dirs: &[".mothx", ".config/mothx"], has_scanner: false },
    AgentCatalogSpec { id: "penguin", name: "PenguinHarness", dirs: &[".penguin", ".config/penguin"], has_scanner: false },
    AgentCatalogSpec { id: "aside", name: "Aside", dirs: &[".aside", ".config/aside"], has_scanner: false },
    AgentCatalogSpec { id: "prime-agent", name: "Prime Agent", dirs: &[".prime-agent", ".config/prime-agent"], has_scanner: false },
    AgentCatalogSpec { id: "mu", name: "mu", dirs: &[".mu", ".config/mu"], has_scanner: false },
    AgentCatalogSpec { id: "zoo-code", name: "Zoo Code", dirs: &[".zoo-code", ".config/zoo-code"], has_scanner: false },
    AgentCatalogSpec { id: "ds-bot", name: "DS Bot", dirs: &[".ds-bot", ".config/ds-bot"], has_scanner: false },
    AgentCatalogSpec { id: "reasonix", name: "Reasonix Studio", dirs: &[".reasonix", "AppData/Roaming/Reasonix", "Library/Application Support/Reasonix"], has_scanner: false },
    AgentCatalogSpec { id: "commandcode", name: "Command Code", dirs: &[".commandcode", ".config/commandcode"], has_scanner: false },
    AgentCatalogSpec { id: "fx", name: "fx", dirs: &[".fx", ".config/fx"], has_scanner: false },
    AgentCatalogSpec { id: "morph", name: "Mister Morph", dirs: &[".morph", ".config/morph"], has_scanner: false },
    AgentCatalogSpec { id: "muse", name: "Muse Code", dirs: &[".muse", ".config/muse"], has_scanner: false },
    AgentCatalogSpec { id: "empryo", name: "Empryo", dirs: &[".empryo", ".config/empryo"], has_scanner: false },
    AgentCatalogSpec { id: "nanobot", name: "nanobot", dirs: &[".nanobot", ".config/nanobot"], has_scanner: false },
    AgentCatalogSpec { id: "miniq", name: "miniQ", dirs: &[".miniq", ".config/miniq"], has_scanner: false },
    AgentCatalogSpec { id: "paimon", name: "Paimon", dirs: &[".paimon", ".config/paimon"], has_scanner: false },
    AgentCatalogSpec { id: "ante", name: "Ante", dirs: &[".ante", ".config/ante"], has_scanner: false },
    AgentCatalogSpec { id: "qwenpaw", name: "QwenPaw", dirs: &[".qwenpaw", ".config/qwenpaw"], has_scanner: false },
    AgentCatalogSpec { id: "vibe", name: "Mistral Vibe", dirs: &[".vibe", ".config/vibe"], has_scanner: false },
    AgentCatalogSpec { id: "minimax-code", name: "MiniMax Code", dirs: &[".minimax-code", ".config/minimax-code"], has_scanner: false },
    AgentCatalogSpec { id: "kigi", name: "Kigi", dirs: &[".kigi", ".config/kigi"], has_scanner: false },
    AgentCatalogSpec { id: "pencil", name: "Pencil", dirs: &[".pencil", "AppData/Roaming/Pencil", "Library/Application Support/Pencil"], has_scanner: false },
    AgentCatalogSpec { id: "paseo", name: "Paseo", dirs: &[".paseo", ".config/paseo"], has_scanner: false },
    AgentCatalogSpec { id: "openpencil", name: "OpenPencil", dirs: &[".openpencil", ".config/openpencil"], has_scanner: false },
    AgentCatalogSpec { id: "openbot", name: "OpenBot", dirs: &[".openbot", ".config/openbot"], has_scanner: false },
    AgentCatalogSpec { id: "craft-agents", name: "Craft Agents", dirs: &[".craft-agents", ".config/craft-agents"], has_scanner: false },
    AgentCatalogSpec { id: "tuanjie-cowork", name: "Tuanjie Cowork", dirs: &[".tuanjie-cowork", "AppData/Roaming/TuanjieCowork"], has_scanner: false },
    AgentCatalogSpec { id: "newmax", name: "NewMax", dirs: &[".newmax", ".config/newmax"], has_scanner: false },
    AgentCatalogSpec { id: "liveagent", name: "LiveAgent", dirs: &[".liveagent", ".config/liveagent"], has_scanner: false },
    AgentCatalogSpec { id: "kirocrew", name: "Kiro Crew", dirs: &[".kirocrew"], has_scanner: false },
    AgentCatalogSpec { id: "openmausbot", name: "OpenMausBot", dirs: &[".openmausbot", ".config/openmausbot"], has_scanner: false },
    AgentCatalogSpec { id: "avibe", name: "Avibe", dirs: &[".avibe", ".config/avibe"], has_scanner: false },
    AgentCatalogSpec { id: "kun", name: "Kun", dirs: &[".kun", ".config/kun"], has_scanner: false },
    AgentCatalogSpec { id: "nowledge-mem", name: "Nowledge Mem", dirs: &[".nowledge-mem", ".config/nowledge-mem"], has_scanner: false },
    AgentCatalogSpec { id: "hanako", name: "OpenHanako", dirs: &[".hanako", ".openhanako", ".config/hanako"], has_scanner: false },
    AgentCatalogSpec { id: "atomcode", name: "AtomCode", dirs: &[".atomcode", ".config/atomcode"], has_scanner: false },
    AgentCatalogSpec { id: "open-code-review", name: "Open Code Review", dirs: &[".open-code-review", ".config/open-code-review"], has_scanner: false },
    AgentCatalogSpec { id: "snow", name: "Snow CLI", dirs: &[".snow", ".config/snow"], has_scanner: false },
    AgentCatalogSpec { id: "alma", name: "Alma", dirs: &[".alma", "AppData/Roaming/Alma", "Library/Application Support/Alma"], has_scanner: false },
    AgentCatalogSpec { id: "shelley", name: "Shelley", dirs: &[".shelley", ".config/shelley"], has_scanner: false },
    AgentCatalogSpec { id: "cindy", name: "Cindy", dirs: &[".cindy", ".config/cindy"], has_scanner: false },
    AgentCatalogSpec { id: "aionui", name: "AionUi", dirs: &[".aionui", "AppData/Roaming/AionUi", "Library/Application Support/AionUi"], has_scanner: false },
    AgentCatalogSpec { id: "lody", name: "Lody", dirs: &[".lody", ".config/lody"], has_scanner: false },
    AgentCatalogSpec { id: "bub", name: "Bub", dirs: &[".bub", ".config/bub"], has_scanner: false },
    AgentCatalogSpec { id: "pi-desktop", name: "PI-Desktop", dirs: &[".pi-desktop", "AppData/Roaming/PI-Desktop", "Library/Application Support/PI-Desktop"], has_scanner: false },
    AgentCatalogSpec { id: "orca", name: "Orca", dirs: &[".orca", ".config/orca", "AppData/Roaming/Orca", "Library/Application Support/Orca"], has_scanner: false },
    AgentCatalogSpec { id: "continue", name: "Continue", dirs: &[".continue"], has_scanner: false },
    AgentCatalogSpec { id: "aider", name: "Aider", dirs: &[".aider"], has_scanner: false },
    AgentCatalogSpec { id: "amp", name: "Amp", dirs: &[".amp", ".config/amp"], has_scanner: false },
    AgentCatalogSpec { id: "kiro", name: "Kiro", dirs: &[".kiro", "AppData/Roaming/Kiro", "Library/Application Support/Kiro"], has_scanner: false },
    AgentCatalogSpec { id: "magpie", name: "magpie", dirs: &[".config/magpie"], has_scanner: false },
];

/// Exact process executable/name to canonical Agent ID lookup (rejects unrelated web wrappers).
pub fn match_process_name(raw_name: &str) -> Option<&'static str> {
    let trimmed = raw_name.trim();
    if trimmed.is_empty() {
        return None;
    }
    let file_part = trimmed.rsplit(['\\', '/']).next().unwrap_or(trimmed);
    let base = file_part
        .strip_suffix(".exe")
        .or_else(|| file_part.strip_suffix(".EXE"))
        .unwrap_or(file_part)
        .to_ascii_lowercase();
    match base.as_str() {
        "antigravity" | "antigravity-cli" | "agy" => Some("antigravity"),
        "codex" | "codex-cli" | "codex-desktop" => Some("codex"),
        "claude" | "claude-code" => Some("claude"),
        "claude-desktop" => Some("claude-desktop"),
        "dsh" | "deepseek harness" => Some("dsh"),
        "opencode" => Some("opencode"),
        "mimocode" => Some("mimocode"),
        "gemini" | "gemini-cli" => Some("gemini"),
        "qwen" | "qwen-code" => Some("qwen"),
        "cursor" => Some("cursor"),
        "trae cn" | "trae-cn" => Some("trae-cn"),
        "trae" => Some("trae"),
        "windsurf" => Some("windsurf"),
        "codebuddy" => Some("codebuddy"),
        "workbuddy" => Some("workbuddy"),
        "qoder" => Some("qoder"),
        "zcode" => Some("zcode"),
        "zed" => Some("zed"),
        "kiro" => Some("kiro"),
        "cherrystudio" | "cherry studio" => Some("cherrystudio"),
        "obsidian" => Some("obsidian"),
        "alma" => Some("alma"),
        "openclaw" => Some("openclaw"),
        "astrbot" => Some("astrbot"),
        "code" => Some("vscode"),
        _ => None,
    }
}

fn agent_display_name(id: &str) -> String {
    if let Some(spec) = AGENT_CATALOG.iter().find(|s| s.id == id) {
        return spec.name.to_string();
    }
    if let Some((base, distro)) = id.split_once("@wsl:") {
        let base_name = AGENT_CATALOG
            .iter()
            .find(|s| s.id == base)
            .map(|s| s.name)
            .unwrap_or(base);
        return format!("{base_name} · WSL {distro}");
    }
    id.to_string()
}

fn newest_under_dir(path: &Path, depth: usize) -> u64 {
    let Ok(md) = fs::metadata(path) else {
        return 0;
    };
    if md.is_file() {
        return md
            .modified()
            .ok()
            .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
            .map(|d| d.as_millis() as u64)
            .unwrap_or(0);
    }
    if depth > 1 {
        return 0;
    }
    let mut newest = 0_u64;
    let Ok(entries) = fs::read_dir(path) else {
        return 0;
    };
    for entry in entries.flatten().take(80) {
        let p = entry.path();
        let name = entry.file_name();
        let name_str = name.to_string_lossy();
        if matches!(
            name_str.as_ref(),
            "node_modules" | ".git" | "Cache" | "Code Cache" | "GPUCache" | "logs"
        ) {
            continue;
        }
        if let Ok(emd) = fs::metadata(&p) {
            let m = emd
                .modified()
                .ok()
                .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                .map(|d| d.as_millis() as u64)
                .unwrap_or(0);
            newest = newest.max(m);
            if emd.is_dir() && depth == 0 {
                newest = newest.max(newest_under_dir(&p, 1));
            }
        }
    }
    newest
}

struct HostExtra {
    at_ms: u64,
    dir: Option<String>,
    wsl_distro: Option<String>,
}

fn read_host_magpie_agents(home: &Path) -> HashMap<String, HostExtra> {
    let mut extra = HashMap::new();
    let mp_dir = home.join(".config").join("magpie");

    if let Ok(raw) = fs::read_to_string(mp_dir.join("applied.json")) {
        if let Ok(Value::Object(map)) = serde_json::from_str::<Value>(&raw) {
            for (id, info) in map {
                let at_ms = info
                    .get("at")
                    .and_then(|v| v.as_str())
                    .and_then(|s| DateTime::parse_from_rfc3339(s).ok())
                    .map(|dt| dt.timestamp_millis().max(0) as u64)
                    .unwrap_or(0);
                let wsl_distro = id.split_once("@wsl:").map(|(_, d)| d.to_string());
                extra.insert(
                    id,
                    HostExtra {
                        at_ms,
                        dir: None,
                        wsl_distro,
                    },
                );
            }
        }
    }

    if let Ok(raw) = fs::read_to_string(mp_dir.join("wsl.json")) {
        match serde_json::from_str::<Value>(&raw) {
            Ok(Value::Object(distros)) => {
                for (distro_key, d) in distros {
                    let distro = d
                        .get("name")
                        .and_then(|v| v.as_str())
                        .unwrap_or(&distro_key)
                        .to_string();
                    let Some(has) = d.get("has").and_then(|v| v.as_object()) else {
                        continue;
                    };
                    let mut bases = HashSet::new();
                    for (k, v) in has {
                        if v.as_bool() != Some(true) {
                            continue;
                        }
                        if let Some(b) = k.strip_prefix("bin:") {
                            bases.insert(b.to_string());
                        } else if let Some(b) = k.strip_prefix("dir:.") {
                            bases.insert(b.to_string());
                        }
                    }
                    for base in bases {
                        let id = format!("{base}@wsl:{distro}");
                        extra.entry(id).or_insert_with(|| {
                            let dir = match (
                                d.get("root").and_then(|v| v.as_str()),
                                d.get("home").and_then(|v| v.as_str()),
                            ) {
                                (Some(root), Some(home_p)) => {
                                    Some(format!("{root}{}\\.{base}", home_p.replace('/', "\\")))
                                }
                                _ => None,
                            };
                            HostExtra {
                                at_ms: 0,
                                dir,
                                wsl_distro: Some(distro.clone()),
                            }
                        });
                    }
                }
            }
            Ok(Value::Array(items)) => {
                for item in items {
                    let Some(id) = item.get("id").and_then(|v| v.as_str()) else {
                        continue;
                    };
                    extra.entry(id.to_string()).or_insert_with(|| HostExtra {
                        at_ms: 0,
                        dir: item
                            .get("dataDir")
                            .and_then(|v| v.as_str())
                            .map(ToString::to_string),
                        wsl_distro: item
                            .get("distro")
                            .and_then(|v| v.as_str())
                            .map(ToString::to_string),
                    });
                }
            }
            _ => {}
        }
    }

    extra
}

/// Detects installation and activity across the full 108-agent registry + `~/.config/magpie/{applied,wsl}.json`.
pub fn detect_all_agents(cfg: &ScanConfig, now_ms: u64) -> Vec<DetectedAgent> {
    let host_extra = read_host_magpie_agents(&cfg.home_dir);
    let mut seen = HashSet::new();
    let mut out = Vec::with_capacity(AGENT_CATALOG.len() + host_extra.len());

    for spec in AGENT_CATALOG {
        seen.insert(spec.id.to_string());
        let mut found_dir: Option<String> = None;
        let mut dir_mtime = 0_u64;
        for rel in spec.dirs {
            let p = if spec.id == "dsh" && *rel == ".dsh" {
                cfg.dsh_sessions_dir
                    .parent()
                    .unwrap_or(&cfg.dsh_sessions_dir)
                    .to_path_buf()
            } else {
                cfg.home_dir.join(rel)
            };
            if p.exists() {
                dir_mtime = newest_under_dir(&p, 0);
                found_dir = Some(p.to_string_lossy().into_owned());
                break;
            }
        }
        let extra = host_extra.get(spec.id);
        let last_active_ms = dir_mtime.max(extra.map(|e| e.at_ms).unwrap_or(0));
        let installed = found_dir.is_some() || extra.is_some();
        let active = last_active_ms > 0 && now_ms.saturating_sub(last_active_ms) < ACTIVE_RECENT_MS;

        out.push(DetectedAgent {
            id: spec.id.to_string(),
            name: spec.name.to_string(),
            installed,
            active,
            data_dir: found_dir
                .or_else(|| extra.and_then(|e| e.dir.clone()))
                .unwrap_or_default(),
            wsl_distro: extra.and_then(|e| e.wsl_distro.clone()),
            scanner: spec.has_scanner,
            host_synced: extra.is_some(),
        });
    }

    for (id, extra) in host_extra {
        if seen.contains(&id) {
            continue;
        }
        let active = extra.at_ms > 0 && now_ms.saturating_sub(extra.at_ms) < ACTIVE_RECENT_MS;
        out.push(DetectedAgent {
            id: id.clone(),
            name: agent_display_name(&id),
            installed: true,
            active,
            data_dir: extra.dir.unwrap_or_default(),
            wsl_distro: extra.wsl_distro,
            scanner: false,
            host_synced: true,
        });
    }

    out.sort_by(|a, b| {
        b.installed
            .cmp(&a.installed)
            .then_with(|| b.active.cmp(&a.active))
            .then_with(|| a.name.cmp(&b.name))
    });
    out
}
