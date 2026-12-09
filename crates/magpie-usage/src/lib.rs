pub mod ledger;
pub mod pricing;
pub mod quotas;

#[cfg(test)]
mod tests {
    use std::fs;
    use std::path::PathBuf;
    use std::time::{SystemTime, UNIX_EPOCH};

    use chrono::{TimeZone, Utc};
    use magpie_contracts::usage::CostQuality;

    use crate::ledger::summarize_tokens;
    use crate::pricing::{cost_of, load_snapshots};
    use crate::quotas::{read_provider_quotas, recommend_quotas};

    fn tmp(label: &str) -> PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let d = std::env::temp_dir().join(format!("magpie-usage-{label}-{nanos}"));
        fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn immutable_historical_pricing_and_honest_unpriced_none() {
        let home = tmp("pricing");
        let cache = home.join(".cache").join("magpie");
        let conf = home.join(".config").join("magpie");
        fs::create_dir_all(&cache).unwrap();
        fs::create_dir_all(&conf).unwrap();

        fs::write(
            cache.join("pricing.json"),
            r#"{
              "version": 1,
              "snapshots": [
                {
                  "effectiveFrom": "2026-12-01T00:00:00Z",
                  "source": "snap-1",
                  "models": {
                    "anthropic/claude-sonnet": { "input": 3.0, "output": 15.0, "cacheRead": 0.3 }
                  }
                },
                {
                  "effectiveFrom": "2026-12-07T00:00:00Z",
                  "source": "snap-2",
                  "models": {
                    "anthropic/claude-sonnet": { "input": 6.0, "output": 30.0, "cacheRead": 0.6 }
                  }
                }
              ]
            }"#,
        )
        .unwrap();

        let snaps = load_snapshots(&home);
        assert_eq!(snaps.len(), 2);

        let dec_02 = Utc.with_ymd_and_hms(2026, 12, 2, 12, 0, 0).unwrap().timestamp_millis();
        let dec_08 = Utc.with_ymd_and_hms(2026, 12, 8, 12, 0, 0).unwrap().timestamp_millis();

        let old_cost = cost_of(&snaps, "claude-sonnet", 1_000_000, 0, 0, 0, None, dec_02);
        assert_eq!(old_cost.quality, CostQuality::Backfilled);
        assert!((old_cost.usd.unwrap() - 3.0).abs() < 1e-6);

        let new_cost = cost_of(&snaps, "claude-sonnet", 1_000_000, 0, 0, 0, None, dec_08);
        assert!((new_cost.usd.unwrap() - 6.0).abs() < 1e-6);

        // Unpriced model MUST return None (never $0.00)
        let unpriced = cost_of(&snaps, "mystery-model", 5000, 1000, 0, 0, None, dec_08);
        assert_eq!(unpriced.usd, None);
        assert_eq!(unpriced.quality, CostQuality::Unknown);

        // Ledger summary & missing quota percentages
        fs::write(
            conf.join("usage.jsonl"),
            concat!(
                r#"{"t":"2026-12-08T10:00:00Z","provider":"anthropic","model":"claude-sonnet","in":1000000,"out":0,"cache_read":0,"ms":120}"#,
                "\n",
                r#"{"t":"2026-12-08T10:01:00Z","provider":"custom","model":"mystery-model","in":1000,"out":500,"ms":80}"#,
                "\n"
            ),
        )
        .unwrap();
        let prev = std::env::var_os("MAGPIE_AGENTS_HOME");
        std::env::set_var("MAGPIE_AGENTS_HOME", &home);
        let summary = summarize_tokens(&home, "24h", dec_08);
        assert_eq!(summary.cost.priced, 1);
        assert_eq!(summary.cost.unpriced, 1);
        assert!((summary.cost.usd.unwrap() - 6.0).abs() < 1e-6);

        fs::write(
            conf.join("quotas.json"),
            r#"{
              "claude/default": {"quota":{"provider":"claude","name":"Claude","windows":[{"name":"5h","used":92}]}},
              "codex/default": {"quota":{"provider":"codex","name":"Codex","windows":[{"name":"wallet","balance":400}]}},
              "qwen/default": {"quota":{"provider":"qwen","name":"Qwen","windows":[{"name":"daily","amount":10,"limit":100}]}}
            }"#,
        )
        .unwrap();
        fs::write(
            conf.join("limit-notices.json"),
            r#"{"claude@default":{"key":"claude@default","why":"rateLimited","status":429,"at":"2026-12-08T11:55:00Z"}}"#,
        )
        .unwrap();

        let qsnap = read_provider_quotas(&home, dec_08);
        let codex_q = qsnap.providers.iter().find(|p| p.provider == "codex").unwrap();
        assert_eq!(codex_q.windows[0].percent, None);
        let recs = recommend_quotas(&qsnap);
        assert!(recs.iter().any(|r| r.kind == "rate-limited" && r.provider == "claude"));
        assert!(recs.iter().any(|r| r.kind == "backup" && r.provider == "qwen"));

        match prev {
            Some(v) => std::env::set_var("MAGPIE_AGENTS_HOME", v),
            None => std::env::remove_var("MAGPIE_AGENTS_HOME"),
        }
        let _ = fs::remove_dir_all(&home);
    }
}
