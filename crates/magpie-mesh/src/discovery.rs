use std::collections::BTreeSet;
use std::net::{Ipv4Addr, Ipv6Addr, UdpSocket};
use std::path::PathBuf;
use std::process::Command;
use std::time::{Duration, Instant};

use magpie_contracts::mesh::{MeshRoute, MeshRouteType};
use serde::{Deserialize, Serialize};
use serde_json::Value;

pub const MAGPIE_MDNS_SERVICE: &str = "_magpiedeck._tcp.local";
const MDNS_MULTICAST_V4: Ipv4Addr = Ipv4Addr::new(224, 0, 0, 251);
const MDNS_PORT: u16 = 5353;
const MDNS_PROBE_TIMEOUT: Duration = Duration::from_millis(150);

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
    #[serde(default)]
    pub mdns_discovered_peers: Vec<String>,
    pub routes: Vec<MeshRoute>,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct MdnsDecodedPacket {
    pub is_response: bool,
    pub questions: Vec<String>,
    pub ptr_targets: Vec<String>,
    pub srv_targets: Vec<(String, u16)>,
    pub addresses: Vec<String>,
}

fn encode_dns_name(name: &str, out: &mut Vec<u8>) -> Result<(), String> {
    let trimmed = name.trim().trim_end_matches('.');
    if trimmed.is_empty() {
        out.push(0);
        return Ok(());
    }
    for label in trimmed.split('.') {
        if label.is_empty() || label.len() > 63 {
            return Err(format!("invalid DNS label `{label}` in `{name}`"));
        }
        out.push(label.len() as u8);
        out.extend_from_slice(label.as_bytes());
    }
    out.push(0);
    Ok(())
}

/// Builds a standard RFC 6762 mDNS PTR query packet for a service (e.g. `_magpiedeck._tcp.local`).
pub fn build_mdns_ptr_query(service_name: &str) -> Result<Vec<u8>, String> {
    let mut pkt = Vec::with_capacity(64);
    // Header: ID=0, Flags=0, QDCOUNT=1, ANCOUNT=0, NSCOUNT=0, ARCOUNT=0
    pkt.extend_from_slice(&[0x00, 0x00, 0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00]);
    encode_dns_name(service_name, &mut pkt)?;
    // QTYPE = PTR (12), QCLASS = IN (1)
    pkt.extend_from_slice(&12_u16.to_be_bytes());
    pkt.extend_from_slice(&1_u16.to_be_bytes());
    Ok(pkt)
}

pub fn build_magpie_mdns_query() -> Vec<u8> {
    build_mdns_ptr_query(MAGPIE_MDNS_SERVICE).unwrap_or_default()
}

fn read_u16_be(pkt: &[u8], offset: usize) -> Result<u16, String> {
    let slice = pkt
        .get(offset..offset + 2)
        .ok_or_else(|| "truncated DNS u16".to_string())?;
    Ok(u16::from_be_bytes([slice[0], slice[1]]))
}

fn read_u32_be(pkt: &[u8], offset: usize) -> Result<u32, String> {
    let slice = pkt
        .get(offset..offset + 4)
        .ok_or_else(|| "truncated DNS u32".to_string())?;
    Ok(u32::from_be_bytes([slice[0], slice[1], slice[2], slice[3]]))
}

/// Decodes a DNS wire-format domain name with compression pointer support and loop protection.
pub fn parse_dns_name(pkt: &[u8], start_offset: usize) -> Result<(String, usize), String> {
    let mut labels = Vec::new();
    let mut cursor = start_offset;
    let mut next_after_name = None;
    let mut jumps = 0_u8;

    loop {
        let len_byte = *pkt
            .get(cursor)
            .ok_or_else(|| "truncated DNS name".to_string())?;
        if (len_byte & 0xC0) == 0xC0 {
            let ptr_lo = *pkt
                .get(cursor + 1)
                .ok_or_else(|| "truncated DNS compression pointer".to_string())?;
            let target = (((len_byte & 0x3F) as usize) << 8) | (ptr_lo as usize);
            if target >= pkt.len() {
                return Err("DNS compression pointer out of bounds".to_string());
            }
            if next_after_name.is_none() {
                next_after_name = Some(cursor + 2);
            }
            jumps += 1;
            if jumps > 16 {
                return Err("DNS compression pointer loop detected".to_string());
            }
            cursor = target;
            continue;
        }
        if (len_byte & 0xC0) != 0 {
            return Err("unsupported DNS label type".to_string());
        }
        if len_byte == 0 {
            let end = next_after_name.unwrap_or(cursor + 1);
            return Ok((labels.join("."), end));
        }
        let label_len = len_byte as usize;
        let label_start = cursor + 1;
        let label_end = label_start + label_len;
        let raw_label = pkt
            .get(label_start..label_end)
            .ok_or_else(|| "truncated DNS label".to_string())?;
        labels.push(String::from_utf8_lossy(raw_label).to_string());
        cursor = label_end;
    }
}

/// Decodes an mDNS query or response packet into structured DNS-SD records.
pub fn decode_mdns_packet(pkt: &[u8]) -> Result<MdnsDecodedPacket, String> {
    if pkt.len() < 12 {
        return Err("mDNS packet shorter than 12-byte DNS header".to_string());
    }
    let flags = read_u16_be(pkt, 2)?;
    let qdcount = read_u16_be(pkt, 4)? as usize;
    let ancount = read_u16_be(pkt, 6)? as usize;
    let nscount = read_u16_be(pkt, 8)? as usize;
    let arcount = read_u16_be(pkt, 10)? as usize;

    let mut out = MdnsDecodedPacket {
        is_response: (flags & 0x8000) != 0,
        ..Default::default()
    };

    let mut cursor = 12_usize;
    for _ in 0..qdcount {
        let (qname, next) = parse_dns_name(pkt, cursor)?;
        if next + 4 > pkt.len() {
            return Err("truncated DNS question".to_string());
        }
        out.questions.push(qname);
        cursor = next + 4;
    }

    let total_rrs = ancount.saturating_add(nscount).saturating_add(arcount);
    for _ in 0..total_rrs {
        if cursor >= pkt.len() {
            break;
        }
        let (rr_name, next) = parse_dns_name(pkt, cursor)?;
        if next + 10 > pkt.len() {
            return Err("truncated DNS resource record header".to_string());
        }
        let rtype = read_u16_be(pkt, next)?;
        let _rclass = read_u16_be(pkt, next + 2)?;
        let _ttl = read_u32_be(pkt, next + 4)?;
        let rdlength = read_u16_be(pkt, next + 8)? as usize;
        let rdata_start = next + 10;
        let rdata_end = rdata_start + rdlength;
        if rdata_end > pkt.len() {
            return Err("truncated DNS resource record rdata".to_string());
        }

        match rtype {
            // PTR
            12 => {
                if let Ok((target, _)) = parse_dns_name(pkt, rdata_start) {
                    if rr_name.eq_ignore_ascii_case(MAGPIE_MDNS_SERVICE)
                        || target.to_ascii_lowercase().contains("_magpiedeck._tcp.local")
                    {
                        out.ptr_targets.push(target);
                    }
                }
            }
            // SRV
            33 if rdlength >= 6 => {
                let port = read_u16_be(pkt, rdata_start + 4)?;
                if let Ok((target, _)) = parse_dns_name(pkt, rdata_start + 6) {
                    out.srv_targets.push((target, port));
                }
            }
            // A
            1 if rdlength == 4 => {
                let ip = Ipv4Addr::new(
                    pkt[rdata_start],
                    pkt[rdata_start + 1],
                    pkt[rdata_start + 2],
                    pkt[rdata_start + 3],
                );
                out.addresses.push(ip.to_string());
            }
            // AAAA
            28 if rdlength == 16 => {
                let mut octets = [0_u8; 16];
                octets.copy_from_slice(&pkt[rdata_start..rdata_end]);
                out.addresses.push(Ipv6Addr::from(octets).to_string());
            }
            _ => {}
        }
        cursor = rdata_end;
    }

    Ok(out)
}

fn probe_mdns_lan_peers(timeout: Duration) -> Vec<String> {
    let Ok(sock) = UdpSocket::bind("0.0.0.0:0") else {
        return Vec::new();
    };
    let _ = sock.set_multicast_ttl_v4(255);
    let _ = sock.join_multicast_v4(&MDNS_MULTICAST_V4, &Ipv4Addr::UNSPECIFIED);
    let _ = sock.set_read_timeout(Some(Duration::from_millis(40)));
    let _ = sock.set_nonblocking(false);

    let query = build_magpie_mdns_query();
    if query.is_empty() {
        return Vec::new();
    }
    let mcast_target = format!("{MDNS_MULTICAST_V4}:{MDNS_PORT}");
    if sock.send_to(&query, &mcast_target).is_err() {
        return Vec::new();
    }

    let deadline = Instant::now() + timeout;
    let mut buf = [0_u8; 1500];
    let mut discovered = BTreeSet::new();

    while Instant::now() < deadline {
        match sock.recv_from(&mut buf) {
            Ok((len, src)) => {
                let Ok(decoded) = decode_mdns_packet(&buf[..len]) else {
                    continue;
                };
                if !decoded.is_response {
                    continue;
                }
                let relevant = !decoded.ptr_targets.is_empty()
                    || decoded
                        .questions
                        .iter()
                        .any(|q| q.eq_ignore_ascii_case(MAGPIE_MDNS_SERVICE));
                if !relevant {
                    continue;
                }
                for (host, port) in &decoded.srv_targets {
                    discovered.insert(format!("{host}:{port}"));
                }
                for addr in &decoded.addresses {
                    discovered.insert(addr.clone());
                }
                if decoded.srv_targets.is_empty() && decoded.addresses.is_empty() {
                    discovered.insert(src.ip().to_string());
                }
            }
            Err(err)
                if matches!(
                    err.kind(),
                    std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut
                ) =>
            {
                continue;
            }
            Err(_) => break,
        }
    }

    discovered.into_iter().collect()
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

    report.mdns_discovered_peers = probe_mdns_lan_peers(MDNS_PROBE_TIMEOUT);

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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mdns_dnssd_query_encode_and_response_decode() {
        let query = build_mdns_ptr_query(MAGPIE_MDNS_SERVICE).unwrap();
        let decoded_q = decode_mdns_packet(&query).unwrap();
        assert!(!decoded_q.is_response);
        assert_eq!(decoded_q.questions, vec!["_magpiedeck._tcp.local"]);

        // Construct an mDNS DNS-SD response with PTR + SRV + A records (including DNS pointer compression)
        let mut resp = Vec::new();
        // Header: ID=0, Flags=0x8400 (response, authoritative), QD=0, AN=1, NS=0, AR=2
        resp.extend_from_slice(&[
            0x00, 0x00, 0x84, 0x00, 0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x02,
        ]);
        // Answer 1: PTR _magpiedeck._tcp.local -> work-pc._magpiedeck._tcp.local
        let service_offset = resp.len();
        encode_dns_name("_magpiedeck._tcp.local", &mut resp).unwrap();
        resp.extend_from_slice(&12_u16.to_be_bytes()); // PTR
        resp.extend_from_slice(&1_u16.to_be_bytes()); // IN
        resp.extend_from_slice(&120_u32.to_be_bytes()); // TTL
        let mut ptr_rdata = Vec::new();
        let instance_offset = resp.len() + 2;
        encode_dns_name("work-pc._magpiedeck._tcp.local", &mut ptr_rdata).unwrap();
        resp.extend_from_slice(&(ptr_rdata.len() as u16).to_be_bytes());
        resp.extend_from_slice(&ptr_rdata);

        // Additional 1: SRV for work-pc._magpiedeck._tcp.local (compressed pointer) -> work-pc.local:7942
        resp.extend_from_slice(&((0xC000 | instance_offset as u16).to_be_bytes()));
        resp.extend_from_slice(&33_u16.to_be_bytes()); // SRV
        resp.extend_from_slice(&1_u16.to_be_bytes()); // IN
        resp.extend_from_slice(&120_u32.to_be_bytes());
        let mut srv_rdata = Vec::new();
        srv_rdata.extend_from_slice(&0_u16.to_be_bytes()); // priority
        srv_rdata.extend_from_slice(&0_u16.to_be_bytes()); // weight
        srv_rdata.extend_from_slice(&7942_u16.to_be_bytes()); // port
        let host_offset = resp.len() + 2 + srv_rdata.len();
        encode_dns_name("work-pc.local", &mut srv_rdata).unwrap();
        resp.extend_from_slice(&(srv_rdata.len() as u16).to_be_bytes());
        resp.extend_from_slice(&srv_rdata);

        // Additional 2: A record for work-pc.local -> 192.168.1.42
        resp.extend_from_slice(&((0xC000 | host_offset as u16).to_be_bytes()));
        resp.extend_from_slice(&1_u16.to_be_bytes()); // A
        resp.extend_from_slice(&1_u16.to_be_bytes()); // IN
        resp.extend_from_slice(&120_u32.to_be_bytes());
        resp.extend_from_slice(&4_u16.to_be_bytes());
        resp.extend_from_slice(&[192, 168, 1, 42]);

        let _ = service_offset;
        let decoded = decode_mdns_packet(&resp).unwrap();
        assert!(decoded.is_response);
        assert_eq!(decoded.ptr_targets, vec!["work-pc._magpiedeck._tcp.local"]);
        assert_eq!(decoded.srv_targets, vec![("work-pc.local".to_string(), 7942)]);
        assert_eq!(decoded.addresses, vec!["192.168.1.42"]);
    }
}
