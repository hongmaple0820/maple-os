use std::path::PathBuf;

use magpie_core::server::{start_daemon, DaemonConfig};

#[tokio::main]
async fn main() {
    let mut port_override: Option<u16> = None;
    let mut home_override: Option<PathBuf> = None;

    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--port" => {
                if let Some(v) = args.next() {
                    if let Ok(p) = v.parse::<u16>() {
                        port_override = Some(p);
                    }
                }
            }
            "--home" => {
                if let Some(v) = args.next() {
                    home_override = Some(PathBuf::from(v));
                }
            }
            _ => {}
        }
    }

    let cfg = DaemonConfig::from_env(port_override, home_override);
    let daemon = match start_daemon(cfg).await {
        Ok(d) => d,
        Err(err) => {
            eprintln!("magpie-deckd startup failed: {err}");
            std::process::exit(1);
        }
    };

    println!(
        "magpie-deckd listening on http://127.0.0.1:{} (home={})",
        daemon.port,
        daemon.deck_home.display()
    );

    let _ = tokio::signal::ctrl_c().await;
    daemon.shutdown().await;
}
