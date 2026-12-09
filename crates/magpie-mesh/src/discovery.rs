use std::net::UdpSocket;
use std::path::PathBuf;
use std::process::Command;

use magpie_contracts::mesh::{MeshRoute, MeshRouteType};
use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct TailscalePeerHint {
    pub host_name: String,
    pub dns_name: String,
    pub ips: Vec<String>,
    pub online: bool,
    pub os: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct DiscoveryReport {
    pub tailscale_installed: bool,
    pub tailscale_online: bool,
    pub tailscale_self_ips: Vec<String>,
    pub tailscale_dns_name: Option<String>,
    pub tailscale_peers: Vec<TailscalePeerHint>,
    pub local_lan_ips: Vec<String>,
    pub routes: Vec<MeshRoute>,
}

fn find_tailscale_binary() -> Option<PathBuf> {
    if cfg!(target_os = "windows") {
        let win_default = PathBuf::from(r"C:\Program Files\Tailscale\tailscale.exe");
        if win_default.exists() {
            return Some(win_default);
        }
    }
    if cfg!(target_os = "macos") {
        let mac_app = PathBuf::from("/Applications/Tailscale.app/Contents/MacOS/Tailscale");
        if mac_app.exists() {
            return Some(mac_app);
        }
    }
    Some(PathBuf::from("tailscale"))
}

fn primary_outbound_lan_ip() -> Option<String> {
    let sock = UdpSocket::bind("0.0.0.0:0").ok()?;
    sock.connect("192.0.2.1:80").ok()?;
    let addr = sock.local_addr().ok()?.ip();
    if addr.is_loopback() || addr.is_unspecified() {
        return None;
    }
    Some(addr.to_string())
}

/// Discovers Tailscale IPs/MagicDNS + primary LAN IPv4 routes for `wss://.../mesh/v1`.
pub fn discover_mesh_routes(mesh_port: u16, include_loopback: bool) -> DiscoveryReport {
    let mut report = DiscoveryReport::default();

    if let Some(bin) = find_tailscale_binary() {
        let mut cmd = Command::new(&bin);
        cmd.arg("status").arg("--json");
        #[cfg(target_os = "windows")]
        {
            use std::os::windows::process::CommandExt;
            const CREATE_NO_WINDOW: u32 = 0x0800_0000;
            cmd.creation_flags(CREATE_NO_WINDOW);
        }
        if let Ok(out) = cmd.output() {
            report.tailscale_installed = true;
            if out.status.success() {
                if let Ok(val) = serde_json::from_slice::<Value>(&out.stdout) {
                    if let Some(self_obj) = val.get("Self") {
                        report.tailscale_online = self_obj
                            .get("Online")
                            .and_then(|v| v.as_bool())
                            .unwrap_or(false);
                        if let Some(dns) = self_obj.get("DNSName").and_then(|v| v.as_str()) {
                            let clean = dns.trim_end_matches('.').to_string();
                            if !clean.is_empty() {
                                report.tailscale_dns_name = Some(clean);
                            }
                        }
                        if let Some(arr) = self_obj.get("TailscaleIPs").and_then(|v| v.as_array()) {
                            for ip in arr.iter().filter_map(|v| v.as_str()) {
                                if !ip.trim().is_empty() {
                                    report.tailscale_self_ips.push(ip.trim().to_string());
                                }
                            }
                        }
                    }
                    if let Some(peers) = val.get("Peer").and_then(|v| v.as_object()) {
                        for p in peers.values() {
                            let host_name = p
                                .get("HostName")
                                .and_then(|v| v.as_str())
                                .unwrap_or_default()
                                .to_string();
                            let dns_name = p
                                .get("DNSName")
                                .and_then(|v| v.as_str())
                                .unwrap_or_default()
                                .trim_end_matches('.')
                                .to_string();
                            let online = p.get("Online").and_then(|v| v.as_bool()).unwrap_or(false);
                            let os = p
                                .get("OS")
                                .and_then(|v| v.as_str())
                                .unwrap_or_default()
                                .to_string();
                            let ips = p
                                .get("TailscaleIPs")
                                .and_then(|v| v.as_array())
                                .map(|arr| {
                                    arr.iter()
                                        .filter_map(|v| v.as_str().map(str::to_string))
                                        .collect::<Vec<_>>()
                                })
                                .unwrap_or_default();
                            if !host_name.is_empty() || !ips.is_empty() {
                                report.tailscale_peers.push(TailscalePeerHint {
                                    host_name,
                                    dns_name,
                                    ips,
                                    online,
                                    os,
                                });
                            }
                        }
                    }
                }
            }
        }
    }

    for ip in &report.tailscale_self_ips {
        let formatted_host = if ip.contains(':') {
            format!("[{ip}]")
        } else {
            ip.clone()
        };
        report.routes.push(MeshRoute {
            route_type: MeshRouteType::Tailscale,
            url: format!("wss://{formatted_host}:{mesh_port}/mesh/v1"),
            latency_ms: None,
        });
    }

    if let Some(lan_ip) = primary_outbound_lan_ip() {
        report.local_lan_ips.push(lan_ip.clone());
        if !report.tailscale_self_ips.contains(&lan_ip) {
            report.routes.push(MeshRoute {
                route_type: MeshRouteType::Mdns,
                url: format!("wss://{lan_ip}:{mesh_port}/mesh/v1"),
                latency_ms: None,
            });
        }
    }

    if include_loopback || report.routes.is_empty() {
        report.routes.push(MeshRoute {
            route_type: MeshRouteType::Custom,
            url: format!("wss://127.0.0.1:{mesh_port}/mesh/v1"),
            latency_ms: None,
        });
    }

    report
}
