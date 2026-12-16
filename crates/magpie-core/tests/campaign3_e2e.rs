use std::fs;
use std::path::PathBuf;

use magpie_core::server::{start_daemon, DaemonConfig};
use serde_json::{json, Value};

fn tmp_dir(tag: &str) -> PathBuf {
    let p = std::env::temp_dir().join(format!(
        "magpie-c3-{tag}-{}-{}",
        std::process::id(),
        uuid::Uuid::new_v4().simple()
    ));
    fs::create_dir_all(&p).unwrap();
    p
}

async fn http_json(
    port: u16,
    method: &str,
    path: &str,
    token: &str,
    body: Option<Value>,
) -> (u16, Value) {
    let client = reqwest::Client::new();
    let url = format!("http://127.0.0.1:{port}{path}");
    let mut req = match method {
        "POST" => client.post(&url),
        "DELETE" => client.delete(&url),
        _ => client.get(&url),
    }
    .header("Authorization", format!("Bearer {token}"));
    if let Some(b) = body {
        req = req.header("Content-Type", "application/json").body(b.to_string());
    }
    let resp = req.send().await.expect("http send");
    let status = resp.status().as_u16();
    let text = resp.text().await.unwrap_or_default();
    let val = serde_json::from_str(&text).unwrap_or_else(|_| json!({ "raw": text }));
    (status, val)
}

#[tokio::test]
async fn campaign3_five_mode_hud_settings_and_multi_pet_interactions_e2e() {
    let root = tmp_dir("pets-hud");
    let deck_home = root.join("deck-home");
    let agents_home = root.join("agents-home");
    fs::create_dir_all(&deck_home).unwrap();
    fs::create_dir_all(&agents_home).unwrap();

    let daemon = start_daemon(DaemonConfig {
        deck_home,
        agents_home,
        http_port: 0,
        environment_id: "env_c3_test".to_string(),
        host_name: "C3-HOST".to_string(),
    })
    .await
    .expect("start_daemon");

    let port = daemon.port;
    let tok = daemon.token.clone();

    // 1. Persist 5th HUD mode ("simple"), persisted capture/click-through flags, and per-pet wardrobe
    let (st_set, saved) = http_json(
        port,
        "POST",
        "/api/settings",
        &tok,
        Some(json!({
            "hudMode": "simple",
            "hideFromCapture": true,
            "clickThroughLocked": true,
            "notchWidth": 210,
            "pet": {
                "skin": "ink",
                "accessories": {
                    "pip": ["hat-crown", "scarf-maple"]
                },
                "perPetSkin": {
                    "agent:claude": "spirit"
                }
            }
        })),
    )
    .await;
    assert_eq!(st_set, 200);
    assert_eq!(saved["hudMode"], "simple");
    assert_eq!(saved["hideFromCapture"], true);
    assert_eq!(saved["clickThroughLocked"], true);
    assert_eq!(saved["notchWidth"], 210);
    assert_eq!(saved["pet"]["accessories"]["pip"][0], "hat-crown");
    assert_eq!(saved["pet"]["perPetSkin"]["agent:claude"], "spirit");

    // Verify reload from SQLite preserves all fields
    let (st_get, loaded) = http_json(port, "GET", "/api/settings", &tok, None).await;
    assert_eq!(st_get, 200);
    assert_eq!(loaded["hudMode"], "simple");
    assert_eq!(loaded["hideFromCapture"], true);
    assert_eq!(loaded["pet"]["accessories"]["pip"][1], "scarf-maple");

    // 2. Multi-Pet Summon, Care (Pet/Feed/Sleep/Wake), Multi-Pet Play, 2D Throw/Move & Dismiss
    let (s_sum, sum_json) = http_json(
        port,
        "POST",
        "/api/pets/interact",
        &tok,
        Some(json!({ "action": "summon", "client": "claude" })),
    )
    .await;
    assert_eq!(s_sum, 200, "summon failed: {sum_json}");
    assert_eq!(sum_json["stage"]["pets"].as_array().unwrap().len(), 2);

    let (s_pet, pet_json) = http_json(
        port,
        "POST",
        "/api/pets/interact",
        &tok,
        Some(json!({ "petId": "pip", "action": "pet" })),
    )
    .await;
    assert_eq!(s_pet, 200);
    assert_eq!(pet_json["stage"]["pets"][0]["mood"], "happy");
    assert_eq!(pet_json["stage"]["pets"][0]["emote"], "heart");
    assert_eq!(pet_json["stage"]["pets"][0]["affection"], 1);

    let (s_feed, feed_json) = http_json(
        port,
        "POST",
        "/api/pets/interact",
        &tok,
        Some(json!({ "petId": "pip", "action": "feed" })),
    )
    .await;
    assert_eq!(s_feed, 200);
    assert_eq!(feed_json["stage"]["pets"][0]["energy"], 100);
    assert_eq!(feed_json["stage"]["pets"][0]["emote"], "snack");

    let (s_sleep, sleep_json) = http_json(
        port,
        "POST",
        "/api/pets/interact",
        &tok,
        Some(json!({ "petId": "pip", "action": "sleep" })),
    )
    .await;
    assert_eq!(s_sleep, 200);
    assert_eq!(sleep_json["stage"]["pets"][0]["mood"], "sleep");

    let (s_play, play_json) = http_json(
        port,
        "POST",
        "/api/pets/interact",
        &tok,
        Some(json!({ "petId": "pip", "action": "play", "targetPetId": "agent:claude" })),
    )
    .await;
    assert_eq!(s_play, 200, "play failed: {play_json}");
    assert_eq!(play_json["stage"]["activePlanes"].as_array().unwrap().len(), 1);
    assert_eq!(play_json["stage"]["activePlanes"][0]["fromPet"], "pip");
    assert_eq!(play_json["stage"]["activePlanes"][0]["toPet"], "agent:claude");

    // 2D move + throw
    let (s_move, move_json) = http_json(
        port,
        "POST",
        "/api/pets/move",
        &tok,
        Some(json!({ "petId": "pip", "x": 320.0, "y": 80.0, "vx": 300.0, "vy": 260.0 })),
    )
    .await;
    assert_eq!(s_move, 200);
    assert_eq!(move_json["stage"]["pets"][0]["emote"], "whee");

    // 3. Say secret redaction + distinct 404 (not found) vs 429 (rate limit)
    let (s_404, _) = http_json(
        port,
        "POST",
        "/api/pets/say",
        &tok,
        Some(json!({ "petId": "nonexistent", "text": "hi" })),
    )
    .await;
    assert_eq!(s_404, 404);

    let (s_say1, say1_json) = http_json(
        port,
        "POST",
        "/api/pets/say",
        &tok,
        Some(json!({ "petId": "pip", "text": "API_KEY=topsecret123 hello", "durationMs": 3000 })),
    )
    .await;
    assert_eq!(s_say1, 200);
    let bubble = say1_json["stage"]["pets"][0]["bubble"].as_str().unwrap();
    assert!(!bubble.contains("topsecret123"));
    assert!(bubble.contains("[REDACTED]"));

    let (s_429, _) = http_json(
        port,
        "POST",
        "/api/pets/say",
        &tok,
        Some(json!({ "petId": "pip", "text": "too fast" })),
    )
    .await;
    assert_eq!(s_429, 429);

    // 4. Emote & Dismiss
    let (s_em, em_json) = http_json(
        port,
        "POST",
        "/api/pets/emote",
        &tok,
        Some(json!({ "petId": "agent:claude", "emote": "party" })),
    )
    .await;
    assert_eq!(s_em, 200);
    assert_eq!(em_json["stage"]["pets"][1]["emote"], "party");

    let (s_dis, dis_json) = http_json(
        port,
        "POST",
        "/api/pets/interact",
        &tok,
        Some(json!({ "petId": "agent:claude", "action": "dismiss" })),
    )
    .await;
    assert_eq!(s_dis, 200);
    assert_eq!(dis_json["stage"]["pets"].as_array().unwrap().len(), 1);

    drop(daemon);
    let _ = fs::remove_dir_all(&root);
}
