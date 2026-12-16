use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::fs::{self, File};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Mutex;
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

static TMP_SEQ: AtomicU64 = AtomicU64::new(0);

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

fn atomic_write_bytes(path: &Path, bytes: &[u8]) -> Result<(), String> {
    let parent = path
        .parent()
        .ok_or_else(|| format!("target path `{}` has no parent", path.display()))?;
    fs::create_dir_all(parent)
        .map_err(|e| format!("failed creating parent dir `{}`: {e}", parent.display()))?;

    let seq = TMP_SEQ.fetch_add(1, Ordering::Relaxed);
    let file_name = path
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("file");
    let tmp_path = parent.join(format!(".{file_name}.tmp.{}.{seq}", std::process::id()));
    let res = (|| -> Result<(), String> {
        let mut f = File::create(&tmp_path)
            .map_err(|e| format!("create temp file `{}` failed: {e}", tmp_path.display()))?;
        f.write_all(bytes)
            .map_err(|e| format!("write temp file `{}` failed: {e}", tmp_path.display()))?;
        f.sync_all()
            .map_err(|e| format!("sync temp file `{}` failed: {e}", tmp_path.display()))?;
        drop(f);
        fs::rename(&tmp_path, path)
            .map_err(|e| format!("atomic rename to `{}` failed: {e}", path.display()))?;
        Ok(())
    })();
    if res.is_err() {
        let _ = fs::remove_file(&tmp_path);
    }
    res
}

fn slugify_id(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    let mut last_dash = false;
    for ch in raw.trim().chars() {
        if ch.is_ascii_alphanumeric() {
            out.push(ch.to_ascii_lowercase());
            last_dash = false;
        } else if !last_dash && !out.is_empty() {
            out.push('-');
            last_dash = true;
        }
    }
    while out.ends_with('-') {
        out.pop();
    }
    if out.is_empty() {
        "mcp-server".to_string()
    } else {
        out
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum McpTransport {
    #[serde(rename = "stdio")]
    Stdio,
    #[serde(rename = "http_bridge")]
    HttpBridge,
}

impl McpTransport {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Stdio => "stdio",
            Self::HttpBridge => "http_bridge",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum McpScope {
    Global,
    Project,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct McpServerEntry {
    pub id: String,
    pub name: String,
    pub transport: McpTransport,
    pub command_or_url: String,
    pub has_secret: bool,
    pub scope: McpScope,
    #[serde(default)]
    pub synced_clients: Vec<String>,
    pub enabled: bool,
    pub created_at: u64,
}

struct McpState {
    servers: Vec<McpServerEntry>,
    secrets: BTreeMap<String, String>,
}

/// Zero-secret MCP registry storing public server metadata separately from encrypted/isolated secrets.
pub struct McpRegistry {
    registry_path: PathBuf,
    secrets_path: PathBuf,
    state: Mutex<McpState>,
}

impl McpRegistry {
    pub fn open(deck_home: &Path) -> Result<Self, String> {
        fs::create_dir_all(deck_home)
            .map_err(|e| format!("failed creating deck_home `{}`: {e}", deck_home.display()))?;
        let registry_path = deck_home.join("mcp-registry.json");
        let secrets_path = deck_home.join("mcp-secrets.json");

        let servers = if registry_path.exists() {
            let raw = fs::read_to_string(&registry_path)
                .map_err(|e| format!("failed reading mcp-registry.json: {e}"))?;
            if raw.trim().is_empty() {
                Vec::new()
            } else {
                serde_json::from_str::<Vec<McpServerEntry>>(&raw)
                    .map_err(|e| format!("failed parsing mcp-registry.json: {e}"))?
            }
        } else {
            Vec::new()
        };

        let secrets = if secrets_path.exists() {
            let raw = fs::read_to_string(&secrets_path)
                .map_err(|e| format!("failed reading mcp-secrets.json: {e}"))?;
            if raw.trim().is_empty() {
                BTreeMap::new()
            } else {
                serde_json::from_str::<BTreeMap<String, String>>(&raw)
                    .map_err(|e| format!("failed parsing mcp-secrets.json: {e}"))?
            }
        } else {
            BTreeMap::new()
        };

        Ok(Self {
            registry_path,
            secrets_path,
            state: Mutex::new(McpState { servers, secrets }),
        })
    }

    fn persist_locked(&self, state: &McpState) -> Result<(), String> {
        let reg_json = serde_json::to_string_pretty(&state.servers)
            .map_err(|e| format!("serialize mcp-registry failed: {e}"))?;
        let sec_json = serde_json::to_string_pretty(&state.secrets)
            .map_err(|e| format!("serialize mcp-secrets failed: {e}"))?;
        atomic_write_bytes(&self.registry_path, reg_json.as_bytes())?;
        atomic_write_bytes(&self.secrets_path, sec_json.as_bytes())?;
        Ok(())
    }

    pub fn list(&self) -> Vec<McpServerEntry> {
        self.state
            .lock()
            .map(|g| g.servers.clone())
            .unwrap_or_default()
    }

    pub fn add_server(
        &self,
        name: String,
        transport: McpTransport,
        command_or_url: String,
        scope: McpScope,
        synced_clients: Vec<String>,
        secret: Option<String>,
    ) -> Result<McpServerEntry, String> {
        let clean_name = name.trim().to_string();
        if clean_name.is_empty() {
            return Err("MCP server name must not be empty".to_string());
        }
        let clean_target = command_or_url.trim().to_string();
        if clean_target.is_empty() {
            return Err("MCP server commandOrUrl must not be empty".to_string());
        }

        let mut guard = self
            .state
            .lock()
            .map_err(|_| "mcp registry lock poisoned".to_string())?;

        let base_id = slugify_id(&clean_name);
        let mut id = base_id.clone();
        let mut idx = 2_usize;
        while guard.servers.iter().any(|s| s.id == id) {
            id = format!("{base_id}-{idx}");
            idx += 1;
        }

        let clean_secret = secret.and_then(|s| {
            let trimmed = s.trim().to_string();
            if trimmed.is_empty() {
                None
            } else {
                Some(trimmed)
            }
        });
        let has_secret = clean_secret.is_some();

        let entry = McpServerEntry {
            id: id.clone(),
            name: clean_name,
            transport,
            command_or_url: clean_target,
            has_secret,
            scope,
            synced_clients,
            enabled: true,
            created_at: now_ms(),
        };

        if let Some(sec) = clean_secret {
            guard.secrets.insert(id, sec);
        }
        guard.servers.push(entry.clone());
        self.persist_locked(&guard)?;
        Ok(entry)
    }

    pub fn delete_server(&self, id: &str) -> Result<bool, String> {
        let mut guard = self
            .state
            .lock()
            .map_err(|_| "mcp registry lock poisoned".to_string())?;
        let before = guard.servers.len();
        guard.servers.retain(|s| s.id != id);
        let removed_secret = guard.secrets.remove(id).is_some();
        let removed = guard.servers.len() != before || removed_secret;
        if removed {
            self.persist_locked(&guard)?;
        }
        Ok(removed)
    }

    /// Returns safe zero-secret stdio-bridge CLI args referencing the server ID without any raw tokens.
    pub fn zero_secret_bridge_snippet(&self, id: &str) -> Result<Vec<String>, String> {
        let guard = self
            .state
            .lock()
            .map_err(|_| "mcp registry lock poisoned".to_string())?;
        let entry = guard
            .servers
            .iter()
            .find(|s| s.id == id)
            .ok_or_else(|| format!("MCP server `{id}` not found"))?;
        Ok(vec![
            "magpie-deck".to_string(),
            "mcp-bridge".to_string(),
            "--server-id".to_string(),
            entry.id.clone(),
            "--transport".to_string(),
            entry.transport.as_str().to_string(),
        ])
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SkillEntry {
    pub id: String,
    pub name: String,
    pub description: String,
    pub source_path: String,
    pub version: String,
    #[serde(default)]
    pub synced_targets: Vec<String>,
    #[serde(default)]
    pub drifted_targets: Vec<String>,
}

#[derive(Debug, Clone)]
struct ParsedSkillFrontmatter {
    name: Option<String>,
    description: Option<String>,
    version: Option<String>,
    is_discovery_stub: bool,
    canonical_source: Option<String>,
}

fn unquote_yaml_scalar(raw: &str) -> String {
    let t = raw.trim();
    if (t.starts_with('"') && t.ends_with('"') && t.len() >= 2)
        || (t.starts_with('\'') && t.ends_with('\'') && t.len() >= 2)
    {
        t[1..t.len() - 1]
            .replace("\\\"", "\"")
            .replace("\\\\", "\\")
    } else {
        t.to_string()
    }
}

fn parse_skill_frontmatter(content: &str) -> ParsedSkillFrontmatter {
    let mut parsed = ParsedSkillFrontmatter {
        name: None,
        description: None,
        version: None,
        is_discovery_stub: false,
        canonical_source: None,
    };

    let normalized = content.replace("\r\n", "\n");
    let mut lines = normalized.lines();
    let Some(first) = lines.next() else {
        return parsed;
    };
    if first.trim() != "---" {
        return parsed;
    }

    for line in lines {
        let trimmed = line.trim();
        if trimmed == "---" {
            break;
        }
        let Some((k, v)) = trimmed.split_once(':') else {
            continue;
        };
        let key = k.trim();
        let val = unquote_yaml_scalar(v);
        match key {
            "name" if !val.is_empty() => parsed.name = Some(val),
            "description" if !val.is_empty() => parsed.description = Some(val),
            "version" if !val.is_empty() => parsed.version = Some(val),
            "magpie-discovery-stub" if val.eq_ignore_ascii_case("true") => {
                parsed.is_discovery_stub = true;
            }
            "canonical-source" if !val.is_empty() => {
                parsed.canonical_source = Some(val);
            }
            _ => {}
        }
    }

    parsed
}

fn escape_yaml_double_quoted(s: &str) -> String {
    s.replace('\\', "\\\\")
        .replace('"', "\\\"")
        .replace('\r', " ")
        .replace('\n', " ")
}

fn is_safe_skill_id(id: &str) -> bool {
    !id.trim().is_empty()
        && !id.contains("..")
        && !id.contains('/')
        && !id.contains('\\')
}

/// Scans AI client skill roots, detects target drift, and writes atomic `SKILL.md` discovery stubs.
#[derive(Debug, Clone, Default)]
pub struct SkillsManager {
    custom_roots: Vec<PathBuf>,
}

impl SkillsManager {
    pub fn new(custom_roots: Vec<PathBuf>) -> Self {
        Self { custom_roots }
    }

    pub fn default_roots(agents_home: &Path) -> Vec<PathBuf> {
        vec![
            agents_home.join(".agents").join("skills"),
            agents_home.join(".claude").join("skills"),
            agents_home.join(".codex").join("skills"),
            agents_home.join(".gemini").join("antigravity").join("skills"),
        ]
    }

    fn all_roots(&self, agents_home: &Path) -> Vec<PathBuf> {
        let mut seen = BTreeSet::new();
        let mut roots = Vec::new();
        for root in Self::default_roots(agents_home)
            .into_iter()
            .chain(self.custom_roots.iter().cloned())
        {
            let key = root.to_string_lossy().to_string();
            if seen.insert(key) {
                roots.push(root);
            }
        }
        roots
    }

    pub fn scan(&self, agents_home: &Path) -> Vec<SkillEntry> {
        struct DiscoveredRecord {
            root: PathBuf,
            skill_file: PathBuf,
            fm: ParsedSkillFrontmatter,
        }

        let roots = self.all_roots(agents_home);
        let mut by_id: HashMap<String, Vec<DiscoveredRecord>> = HashMap::new();

        for root in &roots {
            let Ok(entries) = fs::read_dir(root) else {
                continue;
            };
            for entry in entries.flatten() {
                let dir = entry.path();
                if !dir.is_dir() {
                    continue;
                }
                let Some(id) = dir.file_name().and_then(|s| s.to_str()).map(str::to_string) else {
                    continue;
                };
                if !is_safe_skill_id(&id) {
                    continue;
                }
                let skill_file = dir.join("SKILL.md");
                if !skill_file.is_file() {
                    continue;
                }
                let Ok(content) = fs::read_to_string(&skill_file) else {
                    continue;
                };
                let fm = parse_skill_frontmatter(&content);
                by_id.entry(id).or_default().push(DiscoveredRecord {
                    root: root.clone(),
                    skill_file,
                    fm,
                });
            }
        }

        let mut skills = Vec::new();
        for (id, records) in by_id {
            let canonical_idx = records
                .iter()
                .position(|r| !r.fm.is_discovery_stub)
                .unwrap_or(0);
            let canonical = &records[canonical_idx];

            let name = canonical.fm.name.clone().unwrap_or_else(|| id.clone());
            let description = canonical.fm.description.clone().unwrap_or_default();
            let version = canonical
                .fm
                .version
                .clone()
                .unwrap_or_else(|| "1.0.0".to_string());
            let source_path = canonical.skill_file.to_string_lossy().to_string();

            let mut synced_targets = Vec::new();
            let mut synced_set = BTreeSet::new();
            let mut stale_roots = BTreeSet::new();

            for rec in &records {
                let root_str = rec.root.to_string_lossy().to_string();
                synced_targets.push(root_str.clone());
                synced_set.insert(root_str.clone());

                if rec.fm.is_discovery_stub {
                    let stub_name = rec.fm.name.as_deref().unwrap_or("");
                    let stub_desc = rec.fm.description.as_deref().unwrap_or("");
                    let stub_ver = rec.fm.version.as_deref().unwrap_or("1.0.0");
                    if stub_name != name || stub_desc != description || stub_ver != version {
                        stale_roots.insert(root_str);
                    }
                }
            }
            synced_targets.sort();

            let mut drifted_targets = Vec::new();
            for root in &roots {
                let root_str = root.to_string_lossy().to_string();
                if !synced_set.contains(&root_str) || stale_roots.contains(&root_str) {
                    drifted_targets.push(root_str);
                }
            }

            skills.push(SkillEntry {
                id,
                name,
                description,
                source_path,
                version,
                synced_targets,
                drifted_targets,
            });
        }

        skills.sort_by(|a, b| a.id.cmp(&b.id));
        skills
    }

    pub fn compute_target_drift(
        &self,
        agents_home: &Path,
        skill_id: &str,
        target_dirs: &[PathBuf],
    ) -> Vec<String> {
        let scanned = self.scan(agents_home);
        let Some(skill) = scanned.into_iter().find(|s| s.id == skill_id) else {
            return target_dirs
                .iter()
                .map(|d| d.to_string_lossy().to_string())
                .collect();
        };
        let mut drifted = Vec::new();
        for dir in target_dirs {
            let target_file = dir.join(skill_id).join("SKILL.md");
            if !target_file.is_file() {
                drifted.push(dir.to_string_lossy().to_string());
                continue;
            }
            let Ok(content) = fs::read_to_string(&target_file) else {
                drifted.push(dir.to_string_lossy().to_string());
                continue;
            };
            let fm = parse_skill_frontmatter(&content);
            if fm.is_discovery_stub {
                let stub_name = fm.name.as_deref().unwrap_or("");
                let stub_desc = fm.description.as_deref().unwrap_or("");
                let stub_ver = fm.version.as_deref().unwrap_or("1.0.0");
                if stub_name != skill.name
                    || stub_desc != skill.description
                    || stub_ver != skill.version
                {
                    drifted.push(dir.to_string_lossy().to_string());
                }
            }
        }
        drifted
    }

    /// Writes clean atomic `SKILL.md` discovery stubs for `skill_id` into each requested `target_dirs` root.
    pub fn sync_discovery_stub(
        &self,
        agents_home: &Path,
        skill_id: &str,
        target_dirs: &[PathBuf],
    ) -> Result<Vec<PathBuf>, String> {
        if !is_safe_skill_id(skill_id) {
            return Err(format!("unsafe skill id `{skill_id}`"));
        }
        let skills = self.scan(agents_home);
        let skill = skills
            .into_iter()
            .find(|s| s.id == skill_id)
            .ok_or_else(|| format!("skill `{skill_id}` not found under agents_home"))?;

        let canonical_source = PathBuf::from(&skill.source_path)
            .canonicalize()
            .unwrap_or_else(|_| PathBuf::from(&skill.source_path));

        let stub_body = format!(
            "---\nname: \"{}\"\ndescription: \"{}\"\nversion: \"{}\"\nmagpie-discovery-stub: true\ncanonical-source: \"{}\"\n---\n\n# {}\n\n{}\n\n> Discovery stub managed by Magpie Deck (`{}`). Canonical source: `{}`.\n",
            escape_yaml_double_quoted(&skill.name),
            escape_yaml_double_quoted(&skill.description),
            escape_yaml_double_quoted(&skill.version),
            escape_yaml_double_quoted(&skill.source_path),
            skill.name,
            skill.description,
            skill.id,
            skill.source_path,
        );

        let mut written = Vec::new();
        for target_root in target_dirs {
            let target_dir = target_root.join(skill_id);
            let target_file = target_dir.join("SKILL.md");

            if target_file.exists() {
                if let Ok(canon_target) = target_file.canonicalize() {
                    if canon_target == canonical_source {
                        continue;
                    }
                }
                if let Ok(existing) = fs::read_to_string(&target_file) {
                    let fm = parse_skill_frontmatter(&existing);
                    if !fm.is_discovery_stub {
                        return Err(format!(
                            "refusing to overwrite non-stub canonical SKILL.md at `{}`",
                            target_file.display()
                        ));
                    }
                }
            }

            atomic_write_bytes(&target_file, stub_body.as_bytes())?;
            written.push(target_file);
        }

        Ok(written)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(tag: &str) -> PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        std::env::temp_dir().join(format!("magpie-cap-{tag}-{nanos}"))
    }

    #[test]
    fn mcp_registry_enforces_zero_secret_isolation_and_cleanup() {
        let deck_home = temp_dir("mcp");
        let reg = McpRegistry::open(&deck_home).unwrap();
        let secret_token = "ghp_super_secret_token_999";

        let entry = reg
            .add_server(
                "GitHub Enterprise".to_string(),
                McpTransport::HttpBridge,
                "https://mcp.internal.example/sse".to_string(),
                McpScope::Global,
                vec!["claude".to_string(), "codex".to_string()],
                Some(secret_token.to_string()),
            )
            .unwrap();

        assert!(entry.has_secret);
        assert_eq!(entry.id, "github-enterprise");
        assert_eq!(entry.transport, McpTransport::HttpBridge);

        // Public registry JSON must NEVER contain the raw secret
        let reg_raw = fs::read_to_string(deck_home.join("mcp-registry.json")).unwrap();
        assert!(!reg_raw.contains(secret_token));
        let listed_json = serde_json::to_string(&reg.list()).unwrap();
        assert!(!listed_json.contains(secret_token));

        // Secrets file stores the isolated secret
        let sec_raw = fs::read_to_string(deck_home.join("mcp-secrets.json")).unwrap();
        assert!(sec_raw.contains(secret_token));

        // Bridge CLI args reference server ID only and contain zero raw tokens
        let snippet = reg.zero_secret_bridge_snippet(&entry.id).unwrap();
        assert!(snippet.contains(&entry.id));
        assert!(!snippet.join(" ").contains(secret_token));

        // Reopen persists metadata cleanly
        let reopened = McpRegistry::open(&deck_home).unwrap();
        assert_eq!(reopened.list().len(), 1);
        assert!(reopened.list()[0].has_secret);

        // Delete removes both metadata and isolated secret
        assert!(reopened.delete_server(&entry.id).unwrap());
        assert!(reopened.list().is_empty());
        let sec_after = fs::read_to_string(deck_home.join("mcp-secrets.json")).unwrap();
        assert!(!sec_after.contains(secret_token));

        let _ = fs::remove_dir_all(&deck_home);
    }

    #[test]
    fn skills_manager_scans_computes_drift_and_syncs_atomic_discovery_stubs() {
        let agents_home = temp_dir("skills");
        let source_skill_dir = agents_home.join(".agents").join("skills").join("code-review");
        fs::create_dir_all(&source_skill_dir).unwrap();
        fs::write(
            source_skill_dir.join("SKILL.md"),
            "---\nname: \"Code Review Pro\"\ndescription: \"Reviews diffs for correctness and security.\"\nversion: \"2.1.0\"\n---\n\n# Full Instructions\n",
        )
        .unwrap();

        let custom_root = agents_home.join("custom-skills");
        let mgr = SkillsManager::new(vec![custom_root.clone()]);

        let initial = mgr.scan(&agents_home);
        assert_eq!(initial.len(), 1);
        assert_eq!(initial[0].id, "code-review");
        assert_eq!(initial[0].name, "Code Review Pro");
        assert_eq!(
            initial[0].description,
            "Reviews diffs for correctness and security."
        );
        assert_eq!(initial[0].version, "2.1.0");
        assert_eq!(initial[0].synced_targets.len(), 1);
        assert!(initial[0].drifted_targets.len() >= 3);

        let claude_root = agents_home.join(".claude").join("skills");
        let codex_root = agents_home.join(".codex").join("skills");
        let written = mgr
            .sync_discovery_stub(
                &agents_home,
                "code-review",
                &[claude_root.clone(), codex_root.clone(), custom_root.clone()],
            )
            .unwrap();
        assert_eq!(written.len(), 3);

        let claude_stub = fs::read_to_string(claude_root.join("code-review").join("SKILL.md")).unwrap();
        assert!(claude_stub.contains("magpie-discovery-stub: true"));
        assert!(claude_stub.contains("Code Review Pro"));

        let drift_after = mgr.compute_target_drift(
            &agents_home,
            "code-review",
            &[claude_root, codex_root, custom_root],
        );
        assert!(drift_after.is_empty());

        let after_scan = mgr.scan(&agents_home);
        assert_eq!(after_scan[0].synced_targets.len(), 4);
        assert_eq!(after_scan[0].drifted_targets.len(), 1); // only .gemini/antigravity/skills unsynced

        let _ = fs::remove_dir_all(&agents_home);
    }
}
