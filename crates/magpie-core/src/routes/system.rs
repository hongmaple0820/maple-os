use std::convert::Infallible;
use std::time::Duration;

use axum::extract::{Query, State};
use axum::response::sse::{Event as SseEvent, KeepAlive, Sse};
use axum::response::IntoResponse;
use axum::Json;
use futures_util::stream::Stream;
use magpie_contracts::settings::HudSettings;
use serde::Deserialize;
use serde_json::{json, Value};
use tokio_stream::wrappers::BroadcastStream;
use tokio_stream::StreamExt;

use crate::server::{now_ms, AppState};

pub async fn handle_health(State(state): State<AppState>) -> impl IntoResponse {
    Json(json!({
        "ok": true,
        "version": env!("CARGO_PKG_VERSION"),
        "environmentId": state.config.environment_id,
        "hostLabel": state.config.host_name,
        "at": now_ms(),
    }))
}

pub fn merge_settings(current: HudSettings, patch: &Value) -> HudSettings {
    let Ok(mut base) = serde_json::to_value(current) else {
        return HudSettings::default();
    };
    if let (Some(base_obj), Some(patch_obj)) = (base.as_object_mut(), patch.as_object()) {
        for (k, v) in patch_obj {
            if let (Some(existing_sub), Some(patch_sub)) = (
                base_obj.get_mut(k).and_then(|x| x.as_object_mut()),
                v.as_object(),
            ) {
                for (sk, sv) in patch_sub {
                    existing_sub.insert(sk.clone(), sv.clone());
                }
            } else {
                base_obj.insert(k.clone(), v.clone());
            }
        }
    }
    serde_json::from_value(base).unwrap_or_default()
}

pub async fn handle_get_settings(State(state): State<AppState>) -> impl IntoResponse {
    let settings = state
        .storage
        .load_settings()
        .ok()
        .flatten()
        .unwrap_or_default();
    Json(settings)
}

pub async fn handle_post_settings(
    State(state): State<AppState>,
    Json(patch): Json<Value>,
) -> impl IntoResponse {
    let current = state
        .storage
        .load_settings()
        .ok()
        .flatten()
        .unwrap_or_default();
    let saved = merge_settings(current, &patch);
    let _ = state.storage.save_settings(&saved);
    state
        .event_bus
        .publish("settings", json!({ "settings": saved }));
    Json(saved)
}

#[derive(Deserialize)]
pub struct SseQuery {
    #[serde(default)]
    pub since_seq: Option<u64>,
}

pub async fn handle_sse(
    State(state): State<AppState>,
    Query(q): Query<SseQuery>,
) -> Sse<impl Stream<Item = Result<SseEvent, Infallible>>> {
    let rx = state.event_bus.subscribe();

    let hello = tokio_stream::once(Ok(SseEvent::default()
        .event("hello")
        .data(json!({ "ok": true, "at": now_ms() }).to_string())));

    let (replay_items, max_replayed_seq) = match q.since_seq {
        Some(since) => {
            let events = state.event_bus.replay_since(since, 500);
            let max_seq = events.iter().filter_map(|e| e.seq).max().unwrap_or(since);
            let sse_events: Vec<Result<SseEvent, Infallible>> = events
                .into_iter()
                .map(|ev| {
                    let mut item = SseEvent::default().event(ev.event).data(ev.data.to_string());
                    if let Some(seq) = ev.seq {
                        item = item.id(seq.to_string());
                    }
                    Ok(item)
                })
                .collect();
            (sse_events, Some(max_seq))
        }
        None => (Vec::new(), None),
    };

    let replay_stream = tokio_stream::iter(replay_items);
    let live = BroadcastStream::new(rx).filter_map(move |msg| match msg {
        Ok(ev) => {
            if let (Some(max_s), Some(s)) = (max_replayed_seq, ev.seq) {
                if s <= max_s {
                    return None;
                }
            }
            let mut item = SseEvent::default().event(ev.event).data(ev.data.to_string());
            if let Some(seq) = ev.seq {
                item = item.id(seq.to_string());
            }
            Some(Ok(item))
        }
        Err(_) => None,
    });

    Sse::new(hello.chain(replay_stream).chain(live))
        .keep_alive(KeepAlive::new().interval(Duration::from_secs(15)))
}
