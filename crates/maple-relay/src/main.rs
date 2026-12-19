use maple_relay::{start_relay, RelayConfig};

#[tokio::main]
async fn main() {
    let bind_addr = std::env::var("MAPLE_RELAY_BIND").unwrap_or_else(|_| "0.0.0.0:3480".to_string());
    let required_token = std::env::var("MAPLE_RELAY_TOKEN")
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());

    let running = match start_relay(RelayConfig {
        bind_addr,
        required_token,
    })
    .await
    {
        Ok(r) => r,
        Err(err) => {
            eprintln!("maple-relay startup failed: {err}");
            std::process::exit(1);
        }
    };

    println!(
        "maple-relay listening on http://{} (ws: /v1/ws, zero-trust E2EE blind forwarder)",
        running.addr
    );

    let _ = tokio::signal::ctrl_c().await;
    running.shutdown().await;
}
