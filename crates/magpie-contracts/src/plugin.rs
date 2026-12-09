use std::collections::HashMap;

use serde::{Deserialize, Serialize};
use thiserror::Error;

/// Execution tier of a registered Magpie Deck plugin.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum PluginTier {
    BuiltinCrate,
    AssetPack,
    ExternalRpc,
}

/// Least-privilege capability flags declared in `magpie-plugin.json`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum PluginPermission {
    #[serde(rename = "sessions:read")]
    SessionsRead,
    #[serde(rename = "approvals:read")]
    ApprovalsRead,
    #[serde(rename = "pet:stage-control")]
    PetStageControl,
    #[serde(rename = "network:outbound")]
    NetworkOutbound,
    #[serde(rename = "ui:panel-slot")]
    UiPanelSlot,
}

/// Bilingual EN/ZH string pair required by `maple-strike` standard 8.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LocalizedText {
    pub en: String,
    pub zh: String,
}

/// External out-of-process JSON-RPC runtime declaration.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PluginRuntime {
    pub command: String,
    #[serde(default)]
    pub args: Vec<String>,
    pub transport: String,
}

/// Sandboxed UI panel slot declaration (`sandbox="allow-scripts"`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PluginUiSlot {
    pub id: String,
    pub title: LocalizedText,
    pub entry: String,
    pub sandbox: String,
}

/// Plugin manifest conforming to `magpie-deck.plugin.v2`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PluginManifest {
    pub schema: String,
    pub id: String,
    pub name: LocalizedText,
    pub version: String,
    pub tier: PluginTier,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub runtime: Option<PluginRuntime>,
    #[serde(default)]
    pub activation_events: Vec<String>,
    #[serde(default)]
    pub permissions: Vec<PluginPermission>,
    #[serde(default)]
    pub allowed_hosts: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ui_slot: Option<PluginUiSlot>,
}

/// Optional transparent video asset directory paths for `PetPack v1`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PetVideoAssets {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub webm_alpha: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mov_hevc: Option<String>,
}

/// Layout and hitbox geometry for a pet pack.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PetMetrics {
    pub base_width: u32,
    pub base_height: u32,
    pub ground_offset_y: i32,
    pub bubble_anchor_y: i32,
    #[serde(default)]
    pub hitbox_polygon: Vec<[f64; 2]>,
}

/// Action animation vocabulary exported by a `PetPack v1`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct PetVocab {
    #[serde(default)]
    pub idle: Vec<String>,
    #[serde(default)]
    pub working: Vec<String>,
    #[serde(default)]
    pub waiting: Vec<String>,
    #[serde(default)]
    pub collaborate: Vec<String>,
    #[serde(default)]
    pub happy: Vec<String>,
    #[serde(default)]
    pub sleep: Vec<String>,
}

/// Declarative pet skin/rig/video pack (`magpie-deck.petpack.v1`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PetPackManifest {
    pub schema: String,
    pub id: String,
    pub name: LocalizedText,
    pub author: String,
    pub license: String,
    pub renderer: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub video_assets: Option<PetVideoAssets>,
    pub metrics: PetMetrics,
    #[serde(default)]
    pub vocab: PetVocab,
}

/// Local HTTP Pet Control API request: `POST /api/pets/say`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PetSayRequest {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pet_id: Option<String>,
    pub text: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub duration_ms: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_plugin: Option<String>,
}

/// Local HTTP Pet Control API request: `POST /api/pets/emote`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PetEmoteRequest {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pet_id: Option<String>,
    pub emote: String,
}

/// Read-only snapshot returned by `GET /api/pets/state`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PetStateSnapshot {
    pub pet_id: String,
    pub mood: String,
    pub x: f64,
    pub y: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bubble: Option<String>,
    #[serde(default)]
    pub extra: HashMap<String, String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum ManifestValidationError {
    #[error("unsupported schema `{found}`, expected `{expected}`")]
    InvalidSchema { expected: String, found: String },

    #[error("manifest field `{field}` must not be empty")]
    EmptyField { field: String },

    #[error("external-rpc plugin `{id}` must specify runtime with transport `stdio-jsonrpc`")]
    InvalidExternalRuntime { id: String },

    #[error("uiSlot `{slot_id}` must enforce sandbox = `allow-scripts`")]
    InsecureUiSandbox { slot_id: String },

    #[error("PetPack `{id}` has invalid zero dimensions")]
    InvalidPetDimensions { id: String },
}

pub fn validate_plugin_manifest(manifest: &PluginManifest) -> Result<(), ManifestValidationError> {
    if manifest.schema != "magpie-deck.plugin.v2" {
        return Err(ManifestValidationError::InvalidSchema {
            expected: "magpie-deck.plugin.v2".to_string(),
            found: manifest.schema.clone(),
        });
    }
    if manifest.id.trim().is_empty() {
        return Err(ManifestValidationError::EmptyField {
            field: "id".to_string(),
        });
    }
    if manifest.tier == PluginTier::ExternalRpc {
        match &manifest.runtime {
            Some(rt) if !rt.command.trim().is_empty() && rt.transport == "stdio-jsonrpc" => {}
            _ => {
                return Err(ManifestValidationError::InvalidExternalRuntime {
                    id: manifest.id.clone(),
                });
            }
        }
    }
    if let Some(slot) = &manifest.ui_slot {
        if slot.sandbox != "allow-scripts" {
            return Err(ManifestValidationError::InsecureUiSandbox {
                slot_id: slot.id.clone(),
            });
        }
    }
    Ok(())
}

pub fn validate_petpack_manifest(pack: &PetPackManifest) -> Result<(), ManifestValidationError> {
    if pack.schema != "magpie-deck.petpack.v1" {
        return Err(ManifestValidationError::InvalidSchema {
            expected: "magpie-deck.petpack.v1".to_string(),
            found: pack.schema.clone(),
        });
    }
    if pack.id.trim().is_empty() {
        return Err(ManifestValidationError::EmptyField {
            field: "id".to_string(),
        });
    }
    if pack.metrics.base_width == 0 || pack.metrics.base_height == 0 {
        return Err(ManifestValidationError::InvalidPetDimensions {
            id: pack.id.clone(),
        });
    }
    Ok(())
}
