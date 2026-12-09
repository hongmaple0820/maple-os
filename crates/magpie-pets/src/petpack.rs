use std::fs;
use std::path::{Component, Path, PathBuf};

use magpie_contracts::plugin::{validate_petpack_manifest, PetPackManifest};
use serde::{Deserialize, Serialize};

const MAX_PACK_BYTES: u64 = 32 * 1024 * 1024;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct InstalledPetPack {
    pub manifest: PetPackManifest,
    pub pack_dir: String,
    pub assets: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub primary_webm: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub primary_mov: Option<String>,
}

pub fn is_safe_pack_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 80
        && id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
        && !id.contains("..")
}

fn asset_mime_for_ext(ext: &str) -> Option<&'static str> {
    match ext.to_ascii_lowercase().as_str() {
        "webm" => Some("video/webm"),
        "mov" => Some("video/quicktime"),
        "svg" => Some("image/svg+xml"),
        "png" => Some("image/png"),
        "json" => Some("application/json"),
        _ => None,
    }
}

fn collect_pack_assets(root: &Path, dir: &Path, out: &mut Vec<String>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let p = entry.path();
        if p.is_dir() {
            collect_pack_assets(root, &p, out);
        } else if p.is_file() {
            let ext = p.extension().and_then(|e| e.to_str()).unwrap_or_default();
            if asset_mime_for_ext(ext).is_some() {
                if let Ok(rel) = p.strip_prefix(root) {
                    let norm = rel.to_string_lossy().replace('\\', "/");
                    if norm != "petpack.json" {
                        out.push(norm);
                    }
                }
            }
        }
    }
}

fn load_installed_pack(pack_dir: &Path) -> Option<InstalledPetPack> {
    let raw = fs::read_to_string(pack_dir.join("petpack.json")).ok()?;
    let manifest: PetPackManifest = serde_json::from_str(&raw).ok()?;
    validate_petpack_manifest(&manifest).ok()?;
    if !is_safe_pack_id(&manifest.id) {
        return None;
    }
    let mut assets = Vec::new();
    collect_pack_assets(pack_dir, pack_dir, &mut assets);
    assets.sort();
    let primary_webm = assets
        .iter()
        .find(|a| a.to_ascii_lowercase().ends_with(".webm"))
        .cloned();
    let primary_mov = assets
        .iter()
        .find(|a| a.to_ascii_lowercase().ends_with(".mov"))
        .cloned();

    Some(InstalledPetPack {
        manifest,
        pack_dir: pack_dir.to_string_lossy().into_owned(),
        assets,
        primary_webm,
        primary_mov,
    })
}

pub fn list_packs(deck_home: &Path) -> Vec<InstalledPetPack> {
    let root = deck_home.join("petpacks");
    let Ok(entries) = fs::read_dir(root) else {
        return Vec::new();
    };
    let mut packs = Vec::new();
    for e in entries.flatten() {
        let p = e.path();
        if p.is_dir() {
            if let Some(pack) = load_installed_pack(&p) {
                packs.push(pack);
            }
        }
    }
    packs.sort_by(|a, b| a.manifest.id.cmp(&b.manifest.id));
    packs
}

fn copy_dir_bounded(src: &Path, dst: &Path, total_bytes: &mut u64) -> Result<(), String> {
    fs::create_dir_all(dst).map_err(|e| format!("mkdir failed: {e}"))?;
    let entries = fs::read_dir(src).map_err(|e| format!("read_dir failed: {e}"))?;
    for entry in entries.flatten() {
        let p = entry.path();
        let name = entry.file_name();
        let target = dst.join(&name);
        if p.is_dir() {
            copy_dir_bounded(&p, &target, total_bytes)?;
        } else if p.is_file() {
            let ext = p.extension().and_then(|e| e.to_str()).unwrap_or_default();
            if asset_mime_for_ext(ext).is_none() {
                continue;
            }
            let size = fs::metadata(&p).map(|m| m.len()).unwrap_or(0);
            *total_bytes = total_bytes.saturating_add(size);
            if *total_bytes > MAX_PACK_BYTES {
                return Err("PetPack v1 archive exceeds 32 MiB limit".to_string());
            }
            fs::copy(&p, &target).map_err(|e| format!("copy asset failed: {e}"))?;
        }
    }
    Ok(())
}

/// Validates and imports a `PetPack v1` directory into `<deck_home>/petpacks/<id>/`.
pub fn import_pack_from_dir(
    deck_home: &Path,
    source_dir: &Path,
) -> Result<InstalledPetPack, String> {
    if !source_dir.is_dir() {
        return Err(format!("PetPack directory not found: {}", source_dir.display()));
    }
    let manifest_raw = fs::read_to_string(source_dir.join("petpack.json"))
        .map_err(|e| format!("Missing or unreadable petpack.json: {e}"))?;
    let manifest: PetPackManifest = serde_json::from_str(&manifest_raw)
        .map_err(|e| format!("Invalid petpack.json: {e}"))?;
    validate_petpack_manifest(&manifest).map_err(|e| e.to_string())?;
    if !is_safe_pack_id(&manifest.id) {
        return Err(format!("Unsafe PetPack id `{}`", manifest.id));
    }

    let dest = deck_home.join("petpacks").join(&manifest.id);
    if dest.exists() {
        let _ = fs::remove_dir_all(&dest);
    }
    let mut total_bytes = 0_u64;
    if let Err(err) = copy_dir_bounded(source_dir, &dest, &mut total_bytes) {
        let _ = fs::remove_dir_all(&dest);
        return Err(err);
    }
    load_installed_pack(&dest)
        .ok_or_else(|| "Imported PetPack failed post-copy verification".to_string())
}

/// Resolves an asset path strictly inside `<deck_home>/petpacks/<id>/`, blocking path traversal.
pub fn resolve_pack_asset(
    deck_home: &Path,
    pack_id: &str,
    rel_path: &str,
) -> Result<(PathBuf, &'static str), String> {
    if !is_safe_pack_id(pack_id) {
        return Err("Invalid PetPack id".to_string());
    }
    let rel = Path::new(rel_path);
    if rel.is_absolute()
        || rel
            .components()
            .any(|c| matches!(c, Component::ParentDir | Component::RootDir | Component::Prefix(_)))
    {
        return Err("Path traversal rejected".to_string());
    }
    let pack_root = deck_home
        .join("petpacks")
        .join(pack_id)
        .canonicalize()
        .map_err(|e| format!("PetPack not found: {e}"))?;
    let candidate = pack_root
        .join(rel)
        .canonicalize()
        .map_err(|e| format!("Asset not found: {e}"))?;
    if !candidate.starts_with(&pack_root) {
        return Err("Asset escapes pack directory".to_string());
    }
    let ext = candidate
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or_default();
    let mime = asset_mime_for_ext(ext).ok_or_else(|| "Unsupported PetPack asset type".to_string())?;
    Ok((candidate, mime))
}

pub fn delete_pack(deck_home: &Path, pack_id: &str) -> Result<(), String> {
    if !is_safe_pack_id(pack_id) {
        return Err("Invalid PetPack id".to_string());
    }
    let target = deck_home.join("petpacks").join(pack_id);
    if !target.exists() {
        return Err(format!("PetPack `{pack_id}` not found"));
    }
    fs::remove_dir_all(target).map_err(|e| format!("Delete PetPack failed: {e}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    #[test]
    fn imports_lists_resolves_transparent_video_and_blocks_traversal() {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let root = std::env::temp_dir().join(format!("magpie-petpack-test-{nanos}"));
        let deck_home = root.join("deck-home");
        let src = root.join("src-pack");
        fs::create_dir_all(src.join("assets").join("webm")).unwrap();
        fs::write(
            src.join("petpack.json"),
            r#"{
              "schema": "magpie-deck.petpack.v1",
              "id": "pip-transparent-demo",
              "name": { "en": "Pip WebM Demo", "zh": "小鹊透明视频包" },
              "author": "鸿枫 (hongmaple)",
              "license": "SEE LICENSE IN LICENSE",
              "renderer": "webm-alpha",
              "videoAssets": { "webmAlpha": "assets/webm/" },
              "metrics": { "baseWidth": 96, "baseHeight": 96, "groundOffsetY": 6, "bubbleAnchorY": -12 }
            }"#,
        )
        .unwrap();
        // Minimal EBML WebM header signature
        fs::write(src.join("assets").join("webm").join("idle.webm"), b"\x1A\x45\xDF\xA3webm-demo").unwrap();

        let imported = import_pack_from_dir(&deck_home, &src).unwrap();
        assert_eq!(imported.manifest.id, "pip-transparent-demo");
        assert_eq!(imported.primary_webm.as_deref(), Some("assets/webm/idle.webm"));

        let listed = list_packs(&deck_home);
        assert_eq!(listed.len(), 1);

        let (resolved, mime) =
            resolve_pack_asset(&deck_home, "pip-transparent-demo", "assets/webm/idle.webm").unwrap();
        assert_eq!(mime, "video/webm");
        assert!(resolved.exists());

        assert!(resolve_pack_asset(&deck_home, "pip-transparent-demo", "../petpack.json").is_err());

        delete_pack(&deck_home, "pip-transparent-demo").unwrap();
        assert!(list_packs(&deck_home).is_empty());

        let _ = fs::remove_dir_all(&root);
    }
}
