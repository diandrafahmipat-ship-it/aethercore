use std::collections::HashSet;
use std::net::{IpAddr, TcpListener, UdpSocket};
use std::time::{Duration, Instant};

use serde::Serialize;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PortCheckReport {
    pub java_port: u16,
    pub java_tcp_available: bool,
    pub bedrock_port: u16,
    pub bedrock_udp_available: bool,
    pub endpoint_latency_ms: Option<u32>,
    pub lan_ip: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SuggestedPorts {
    pub java_port: u16,
    pub bedrock_port: u16,
    pub java_was_busy: bool,
    pub bedrock_was_busy: bool,
    pub lan_ip: Option<String>,
}

/// Detects the primary non-loopback LAN IPv4 address via OS routing table lookup (no packet sent).
pub fn detect_lan_ipv4() -> Option<String> {
    let sock = UdpSocket::bind("0.0.0.0:0").ok()?;
    if sock.connect("1.1.1.1:80").is_err() && sock.connect("8.8.8.8:80").is_err() {
        return None;
    }
    match sock.local_addr().ok()?.ip() {
        IpAddr::V4(v4) if !v4.is_loopback() && !v4.is_unspecified() => Some(v4.to_string()),
        _ => None,
    }
}

/// Tests whether a local TCP port can be bound on both wildcard (`0.0.0.0`) and loopback (`127.0.0.1`).
pub fn is_tcp_port_free(port: u16) -> bool {
    if port < 1024 {
        return false;
    }
    if TcpListener::bind(("0.0.0.0", port)).is_err() {
        return false;
    }
    TcpListener::bind(("127.0.0.1", port)).is_ok()
}

/// Tests whether a local UDP port can be bound on both wildcard (`0.0.0.0`) and loopback (`127.0.0.1`).
pub fn is_udp_port_free(port: u16) -> bool {
    if port < 1024 {
        return false;
    }
    if UdpSocket::bind(("0.0.0.0", port)).is_err() {
        return false;
    }
    UdpSocket::bind(("127.0.0.1", port)).is_ok()
}

/// Finds the first available TCP port starting at `preferred` that is neither in `reserved`
/// nor occupied by any active process on the host OS.
pub fn find_free_tcp_port(preferred: u16, reserved: &HashSet<u16>) -> Option<u16> {
    let start = preferred.max(1024);
    for offset in 0..=400u16 {
        let Some(candidate) = start.checked_add(offset) else {
            break;
        };
        if reserved.contains(&candidate) {
            continue;
        }
        if is_tcp_port_free(candidate) {
            return Some(candidate);
        }
    }
    None
}

/// Finds the first available UDP port starting at `preferred` that is neither in `reserved`
/// nor occupied by any active process on the host OS.
pub fn find_free_udp_port(preferred: u16, reserved: &HashSet<u16>) -> Option<u16> {
    let start = preferred.max(1024);
    for offset in 0..=400u16 {
        let Some(candidate) = start.checked_add(offset) else {
            break;
        };
        if reserved.contains(&candidate) {
            continue;
        }
        if is_udp_port_free(candidate) {
            return Some(candidate);
        }
    }
    None
}

/// Suggests conflict-free Java TCP and Bedrock UDP ports against both existing servers and live OS sockets.
pub fn suggest_conflict_free_ports(
    preferred_java: u16,
    preferred_bedrock: u16,
    reserved_tcp: &HashSet<u16>,
    reserved_udp: &HashSet<u16>,
) -> SuggestedPorts {
    let pref_j = preferred_java.max(1024);
    let pref_b = preferred_bedrock.max(1024);

    let java_free_at_pref = !reserved_tcp.contains(&pref_j) && is_tcp_port_free(pref_j);
    let java_port = if java_free_at_pref {
        pref_j
    } else {
        find_free_tcp_port(pref_j.saturating_add(1), reserved_tcp).unwrap_or(pref_j)
    };

    let bedrock_free_at_pref = !reserved_udp.contains(&pref_b) && is_udp_port_free(pref_b);
    let bedrock_port = if bedrock_free_at_pref {
        pref_b
    } else {
        find_free_udp_port(pref_b.saturating_add(1), reserved_udp).unwrap_or(pref_b)
    };

    SuggestedPorts {
        java_port,
        bedrock_port,
        java_was_busy: !java_free_at_pref,
        bedrock_was_busy: !bedrock_free_at_pref,
        lan_ip: detect_lan_ipv4(),
    }
}

/// Checks whether local TCP and UDP ports are free to bind and optionally probes TCP latency to a remote endpoint.
pub async fn check_ports_and_latency(
    java_port: u16,
    bedrock_port: u16,
    probe_endpoint: Option<&str>,
) -> PortCheckReport {
    let java_tcp_available = is_tcp_port_free(java_port);
    let bedrock_udp_available = is_udp_port_free(bedrock_port);

    let endpoint_latency_ms = if let Some(ep) = probe_endpoint {
        probe_tcp_latency_ms(ep).await
    } else {
        None
    };

    PortCheckReport {
        java_port,
        java_tcp_available,
        bedrock_port,
        bedrock_udp_available,
        endpoint_latency_ms,
        lan_ip: detect_lan_ipv4(),
    }
}

/// Measures TCP handshake round-trip latency (ms) to a `host:port` endpoint.
pub async fn probe_tcp_latency_ms(endpoint: &str) -> Option<u32> {
    let target = if endpoint.contains(':') {
        endpoint.to_string()
    } else {
        format!("{endpoint}:25565")
    };
    let start = Instant::now();
    let res = tokio::time::timeout(
        Duration::from_secs(3),
        tokio::net::TcpStream::connect(&target),
    )
    .await;

    match res {
        Ok(Ok(_stream)) => Some(start.elapsed().as_millis().min(u32::MAX as u128) as u32),
        _ => None,
    }
}
