use std::fs;
use std::path::Path;

use magpie_contracts::settings::HudSettings;

use crate::storage::Storage;

/// Non-destructively imports `~/.magpie-agents/hud-settings.json` on first launch into `deck.sqlite`.
/// Never deletes or mutates `~/.magpie-agents/`.
pub fn migrate_legacy_magpie_agents(
    deck_home: &Path,
    agents_home: &Path,
    storage: &Storage,
) -> Result<bool, String> {
    let marker = deck_home.join("migrated.marker");
    if marker.exists() {
        return Ok(false);
    }

    let legacy_settings = agents_home.join(".magpie-agents").join("hud-settings.json");
    let mut imported = false;
    if legacy_settings.exists() {
        if let Ok(raw) = fs::read_to_string(&legacy_settings) {
            if let Ok(parsed) = serde_json::from_str::<HudSettings>(&raw) {
                storage.save_settings(&parsed)?;
                imported = true;
            }
        }
    }

    fs::create_dir_all(deck_home).map_err(|e| format!("create deck_home failed: {e}"))?;
    fs::write(
        &marker,
        format!(
            "{{\"migrated\":true,\"legacySettingsImported\":{imported}}}\n"
        ),
    )
    .map_err(|e| format!("write migrated.marker failed: {e}"))?;

    Ok(imported)
}
