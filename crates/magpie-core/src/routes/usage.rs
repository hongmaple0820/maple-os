use std::path::Path;

use axum::extract::{Query, State};
use axum::response::IntoResponse;
use axum::Json;
use magpie_usage::ledger::{empty_usage_summary, UsageSummary};
use magpie_usage::quotas::{read_provider_quotas, recommend_quotas};
use serde::Deserialize;
use serde_json::{json, Value};

use crate::server::{now_ms, sync_usage_ledger_blocking, AppState};

#[derive(Deserialize)]
pub struct PeriodQuery {
    #[serde(default)]
    pub period: Option<String>,
}

#[derive(Deserialize)]
pub struct ForceQuery {
    #[serde(default)]
    pub force: bool,
}

pub async fn get_usage_summary_for_period(state: &AppState, period: &str) -> UsageSummary {
    let active = state.usage_active.lock().map(|g| *g).unwrap_or(true);
    if !active {
        return empty_usage_summary(period, "disabled");
    }
    let st = state.clone();
    let period_owned = period.to_string();
    tokio::task::spawn_blocking(move || {
        let _ = sync_usage_ledger_blocking(&st);
        st.storage
            .summarize_usage_ledger(&period_owned, now_ms() as i64)
            .unwrap_or_else(|_| empty_usage_summary(&period_owned, "none"))
    })
    .await
    .unwrap_or_else(|_| empty_usage_summary(period, "none"))
}

pub async fn handle_quotas(State(state): State<AppState>) -> impl IntoResponse {
    let q = read_provider_quotas(&state.config.agents_home, now_ms() as i64);
    Json(json!({
        "at": q.at,
        "clients": [],
        "providers": q.providers,
        "limitNotices": q.limit_notices,
        "path": q.path
    }))
}

pub async fn handle_tokens(
    State(state): State<AppState>,
    Query(q): Query<PeriodQuery>,
) -> impl IntoResponse {
    let period = q.period.as_deref().unwrap_or("24h");
    Json(get_usage_summary_for_period(&state, period).await)
}

pub async fn handle_tokens_series(
    State(state): State<AppState>,
    Query(q): Query<PeriodQuery>,
) -> impl IntoResponse {
    let period = q.period.as_deref().unwrap_or("24h").to_string();
    let active = state.usage_active.lock().map(|g| *g).unwrap_or(true);
    if !active {
        return Json(json!({ "period": period, "buckets": [] }));
    }
    let st = state.clone();
    let p_clone = period.clone();
    let buckets = tokio::task::spawn_blocking(move || {
        let _ = sync_usage_ledger_blocking(&st);
        st.storage
            .summarize_usage_series(&p_clone, now_ms() as i64)
            .unwrap_or_default()
    })
    .await
    .unwrap_or_default();
    Json(json!({
        "at": now_ms(),
        "period": period,
        "buckets": buckets,
    }))
}

pub async fn handle_recommendations(State(state): State<AppState>) -> impl IntoResponse {
    let q = read_provider_quotas(&state.config.agents_home, now_ms() as i64);
    Json(json!({
        "at": now_ms(),
        "recommendations": recommend_quotas(&q)
    }))
}

pub fn local_free_channels(agents_home: &Path) -> Vec<Value> {
    let snap = read_provider_quotas(agents_home, now_ms() as i64);
    let mut rows = Vec::new();
    for p in snap.providers {
        if p.drift.is_some() {
            continue;
        }
        let best = p
            .windows
            .iter()
            .find(|w| !w.aside)
            .or_else(|| p.windows.first());
        let Some(w) = best else {
            continue;
        };
        if w.percent.is_none_or(|pct| pct < 95.0) || w.left.is_some() {
            rows.push(json!({
                "provider": p.provider,
                "name": p.name,
                "window": w.name,
                "usedPct": w.percent,
                "left": w.left,
                "resetsAt": w.resets_at,
                "display": w.display,
            }));
        }
    }
    rows.truncate(12);
    rows
}

pub async fn handle_intel_resets(
    State(state): State<AppState>,
    Query(q): Query<ForceQuery>,
) -> impl IntoResponse {
    let settings = state
        .storage
        .load_settings()
        .ok()
        .flatten()
        .unwrap_or_default();
    Json(state.intel.get_resets(&settings.intel, q.force).await)
}

pub async fn handle_intel_briefing(
    State(state): State<AppState>,
    Query(q): Query<ForceQuery>,
) -> impl IntoResponse {
    let settings = state
        .storage
        .load_settings()
        .ok()
        .flatten()
        .unwrap_or_default();
    Json(state.intel.get_briefing(&settings.intel, q.force).await)
}

pub async fn handle_intel_deals(
    State(state): State<AppState>,
    Query(q): Query<ForceQuery>,
) -> impl IntoResponse {
    let settings = state
        .storage
        .load_settings()
        .ok()
        .flatten()
        .unwrap_or_default();
    let local = local_free_channels(&state.config.agents_home);
    Json(state.intel.get_deals(&settings.intel, local, q.force).await)
}

pub async fn handle_intel_health(State(state): State<AppState>) -> impl IntoResponse {
    let settings = state
        .storage
        .load_settings()
        .ok()
        .flatten()
        .unwrap_or_default();
    Json(json!({
        "at": now_ms(),
        "providers": state.intel.health_snapshot(&settings.intel),
    }))
}

pub async fn handle_intel_refresh(State(state): State<AppState>) -> impl IntoResponse {
    let settings = state
        .storage
        .load_settings()
        .ok()
        .flatten()
        .unwrap_or_default();
    let local = local_free_channels(&state.config.agents_home);
    let (resets, briefing, deals) = tokio::join!(
        state.intel.get_resets(&settings.intel, true),
        state.intel.get_briefing(&settings.intel, true),
        state.intel.get_deals(&settings.intel, local, true),
    );
    state
        .event_bus
        .publish("intel", json!({ "action": "refreshed" }));
    Json(json!({
        "ok": true,
        "resets": resets,
        "briefing": briefing,
        "deals": deals,
    }))
}
