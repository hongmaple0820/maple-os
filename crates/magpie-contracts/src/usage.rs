use serde::{Deserialize, Serialize};
use thiserror::Error;

/// Provenance quality of a recorded token cost or quota percentage.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum CostQuality {
    Exact,
    Backfilled,
    Approximate,
    Unknown,
}

/// Ledger row for token usage & immutable event-time cost snapshot.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UsageEntry {
    pub entry_id: String,
    pub session_id: String,
    pub provider: String,
    pub model: String,
    pub tokens_in: u64,
    pub tokens_out: u64,
    pub cache_read: u64,
    pub cache_write: u64,
    #[serde(default)]
    pub cost_usd: Option<f64>,
    pub cost_quality: CostQuality,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub price_snap_at: Option<String>,
    pub observed_at: u64,
}

/// Arbitrated provider quota window without fabricating missing percentages.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct QuotaWindow {
    pub provider: String,
    pub window_label: String,
    #[serde(default)]
    pub remaining_pct: Option<f64>,
    pub quality: CostQuality,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reset_at: Option<u64>,
    pub observed_at: u64,
}

/// Honesty violation for fabricated cost or quota metrics.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum UsageHonestyError {
    #[error("usage entry `{entry_id}` has costQuality=unknown but supplied a numeric costUsd")]
    FabricatedUnknownCost { entry_id: String },

    #[error("usage entry `{entry_id}` has non-unknown costQuality `{quality:?}` without costUsd")]
    MissingPricedCost {
        entry_id: String,
        quality: CostQuality,
    },

    #[error("usage entry `{entry_id}` has invalid negative or non-finite costUsd")]
    InvalidCostNumber { entry_id: String },

    #[error("quota window `{provider}/{window_label}` has quality=unknown but supplied remainingPct")]
    FabricatedUnknownQuota {
        provider: String,
        window_label: String,
    },

    #[error("quota window `{provider}/{window_label}` has out-of-range or non-finite remainingPct")]
    InvalidQuotaPercentage {
        provider: String,
        window_label: String,
    },
}

/// Validates that unpriced models preserve `cost_usd: None` + `CostQuality::Unknown`.
pub fn validate_usage_entry(entry: &UsageEntry) -> Result<(), UsageHonestyError> {
    match (entry.cost_quality, entry.cost_usd) {
        (CostQuality::Unknown, Some(_)) => Err(UsageHonestyError::FabricatedUnknownCost {
            entry_id: entry.entry_id.clone(),
        }),
        (CostQuality::Unknown, None) => Ok(()),
        (quality, None) => Err(UsageHonestyError::MissingPricedCost {
            entry_id: entry.entry_id.clone(),
            quality,
        }),
        (_, Some(cost)) => {
            if !cost.is_finite() || cost < 0.0 {
                Err(UsageHonestyError::InvalidCostNumber {
                    entry_id: entry.entry_id.clone(),
                })
            } else {
                Ok(())
            }
        }
    }
}

/// Validates that missing quota percentages preserve `remaining_pct: None` + `CostQuality::Unknown`.
pub fn validate_quota_window(window: &QuotaWindow) -> Result<(), UsageHonestyError> {
    match (window.quality, window.remaining_pct) {
        (CostQuality::Unknown, Some(_)) => Err(UsageHonestyError::FabricatedUnknownQuota {
            provider: window.provider.clone(),
            window_label: window.window_label.clone(),
        }),
        (CostQuality::Unknown, None) => Ok(()),
        (_, None) => Err(UsageHonestyError::InvalidQuotaPercentage {
            provider: window.provider.clone(),
            window_label: window.window_label.clone(),
        }),
        (_, Some(pct)) => {
            if !pct.is_finite() || !(0.0..=100.0).contains(&pct) {
                Err(UsageHonestyError::InvalidQuotaPercentage {
                    provider: window.provider.clone(),
                    window_label: window.window_label.clone(),
                })
            } else {
                Ok(())
            }
        }
    }
}
