use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr, SocketAddrV4, UdpSocket};
use std::time::Duration;

use rand::RngCore;
use tokio::net::UdpSocket as TokioUdpSocket;

use crate::infrastructure::networking::upnp::{
    compute_webrtc_port, detect_local_ipv4, map_upnp_ports,
};

const STUN_MAGIC_COOKIE: u32 = 0x2112_A442;
const STUN_BINDING_REQUEST: u16 = 0x0001;
const STUN_BINDING_RESPONSE: u16 = 0x0101;
const STUN_ATTR_MAPPED_ADDRESS: u16 = 0x0001;
const STUN_ATTR_XOR_MAPPED_ADDRESS: u16 = 0x0020;

const NAT_PMP_PORT: u16 = 5351;
const NAT_PMP_VERSION: u8 = 0;
const NAT_PMP_OP_PUBLIC_ADDR: u8 = 0;
const NAT_PMP_OP_MAP_UDP: u8 = 1;
const NAT_PMP_OP_MAP_TCP: u8 = 2;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NatTopology {
    DirectPublic,
    EndpointIndependentCone,
    CgnatConeP2p,
    SymmetricOrCgnat,
    Unknown,
}

impl NatTopology {
    pub fn display_label(&self) -> &'static str {
        match self {
            Self::DirectPublic => "Public Direct IPv4 (0 Relay)",
            Self::EndpointIndependentCone => "Cone NAT (WebRTC P2P Ready)",
            Self::CgnatConeP2p => "Cone CGNAT · P2P Ready",
            Self::SymmetricOrCgnat => "Strict Symmetric CGNAT",
            Self::Unknown => "NAT Terdeteksi Otomatis",
        }
    }
}

/// Zero-traffic OS routing-table snapshot used to detect Wi-Fi off/on, SSID switch,
/// DHCP LAN IP reassignment, gateway change, or ISP IPv6 prefix rotation within seconds.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct NetworkFingerprint {
    pub local_ipv4: Option<Ipv4Addr>,
    pub gateway_ipv4: Option<Ipv4Addr>,
    pub global_ipv6: Option<Ipv6Addr>,
}

impl NetworkFingerprint {
    pub fn capture() -> Self {
        Self {
            local_ipv4: detect_local_ipv4().ok(),
            gateway_ipv4: detect_default_gateway_ipv4(),
            global_ipv6: detect_global_ipv6(),
        }
    }

    pub fn is_online(&self) -> bool {
        self.local_ipv4.is_some() || self.global_ipv6.is_some()
    }

    pub fn describe(&self) -> String {
        let lan = self
            .local_ipv4
            .map(|ip| ip.to_string())
            .unwrap_or_else(|| "offline".into());
        let gw = self
            .gateway_ipv4
            .map(|ip| ip.to_string())
            .unwrap_or_else(|| "-".into());
        let v6 = self
            .global_ipv6
            .map(|ip| ip.to_string())
            .unwrap_or_else(|| "tidak aktif".into());
        format!("LAN {lan} (GW {gw}) · IPv6 {v6}")
    }
}

#[derive(Debug, Clone)]
pub struct StunObservation {
    pub external_ip: Ipv4Addr,
    pub mapped_port_primary: u16,
    pub mapped_port_secondary: Option<u16>,
    pub endpoint_independent: bool,
}

#[derive(Debug, Clone)]
pub struct NatPmpLeaseResult {
    pub gateway: Ipv4Addr,
    pub external_ip: Ipv4Addr,
    pub java_tcp_mapped: bool,
    pub bedrock_udp_mapped: bool,
    pub bedrock_tcp_mapped: bool,
    pub webrtc_udp_mapped: bool,
}

#[derive(Debug, Clone)]
pub struct DirectNetworkReport {
    pub local_lan_ip: Option<Ipv4Addr>,
    pub stun_public_ip: Option<Ipv4Addr>,
    pub router_wan_ip: Option<Ipv4Addr>,
    pub global_ipv6: Option<Ipv6Addr>,
    pub nat_topology: NatTopology,
    pub mapper_used: Option<String>,
    pub java_tcp_mapped: bool,
    pub bedrock_udp_mapped: bool,
    pub bedrock_tcp_mapped: bool,
    pub webrtc_udp_mapped: bool,
    pub is_cgnat: bool,
    pub stun_endpoint_independent: Option<bool>,
}

/// Returns true if an IPv4 address is RFC 1918 private, RFC 6598 CGNAT (`100.64.0.0/10`),
/// loopback, link-local, documentation, or unspecified (i.e. NOT publicly routable on the Internet).
pub fn is_private_or_cgnat_ipv4(ip: Ipv4Addr) -> bool {
    let o = ip.octets();
    ip.is_private()
        || ip.is_loopback()
        || ip.is_link_local()
        || ip.is_unspecified()
        || ip.is_broadcast()
        || ip.is_multicast()
        // RFC 6598 Carrier-Grade NAT shared address space: 100.64.0.0/10
        || (o[0] == 100 && (o[1] & 0xC0) == 64)
}

/// Returns true if an IPv6 address is globally routable unicast (`2000::/3`).
pub fn is_global_unicast_ipv6(ip: Ipv6Addr) -> bool {
    if ip.is_loopback() || ip.is_unspecified() || ip.is_multicast() {
        return false;
    }
    let segs = ip.segments();
    // 2000::/3 global unicast block (excludes fe80:: link-local, fc00::/7 ULA)
    (segs[0] & 0xE000) == 0x2000
}

/// Discovers a globally routable IPv6 address on this machine via OS routing table lookup (zero packets sent).
pub fn detect_global_ipv6() -> Option<Ipv6Addr> {
    let sock = UdpSocket::bind("[::]:0").ok()?;
    if sock.connect("[2606:4700:4700::1111]:443").is_err()
        && sock.connect("[2001:4860:4860::8888]:443").is_err()
    {
        return None;
    }
    match sock.local_addr().ok()?.ip() {
        IpAddr::V6(v6) if is_global_unicast_ipv6(v6) => Some(v6),
        _ => None,
    }
}

/// Builds a 20-byte RFC 5389 STUN Binding Request packet with a given 12-byte transaction ID.
pub fn build_stun_binding_request(tx_id: [u8; 12]) -> [u8; 20] {
    let mut buf = [0u8; 20];
    buf[0..2].copy_from_slice(&STUN_BINDING_REQUEST.to_be_bytes());
    buf[2..4].copy_from_slice(&0u16.to_be_bytes()); // message length = 0
    buf[4..8].copy_from_slice(&STUN_MAGIC_COOKIE.to_be_bytes());
    buf[8..20].copy_from_slice(&tx_id);
    buf
}

/// Parses an RFC 5389 STUN Binding Response and extracts the external IPv4 + mapped port
/// from `XOR-MAPPED-ADDRESS` (preferred) or `MAPPED-ADDRESS`.
pub fn parse_stun_binding_response(packet: &[u8], expected_tx_id: &[u8; 12]) -> Option<SocketAddrV4> {
    if packet.len() < 20 {
        return None;
    }
    let msg_type = u16::from_be_bytes([packet[0], packet[1]]);
    if msg_type != STUN_BINDING_RESPONSE {
        return None;
    }
    let msg_len = u16::from_be_bytes([packet[2], packet[3]]) as usize;
    let cookie = u32::from_be_bytes([packet[4], packet[5], packet[6], packet[7]]);
    if cookie != STUN_MAGIC_COOKIE {
        return None;
    }
    if &packet[8..20] != expected_tx_id {
        return None;
    }

    let end = (20 + msg_len).min(packet.len());
    let mut offset = 20usize;
    let mut fallback_mapped: Option<SocketAddrV4> = None;

    while offset + 4 <= end {
        let attr_type = u16::from_be_bytes([packet[offset], packet[offset + 1]]);
        let attr_len = u16::from_be_bytes([packet[offset + 2], packet[offset + 3]]) as usize;
        offset += 4;
        if offset + attr_len > end {
            break;
        }
        let val = &packet[offset..offset + attr_len];

        if attr_type == STUN_ATTR_XOR_MAPPED_ADDRESS && attr_len >= 8 && val[1] == 0x01 {
            let xport = u16::from_be_bytes([val[2], val[3]]) ^ ((STUN_MAGIC_COOKIE >> 16) as u16);
            let xip = u32::from_be_bytes([val[4], val[5], val[6], val[7]]) ^ STUN_MAGIC_COOKIE;
            return Some(SocketAddrV4::new(Ipv4Addr::from(xip), xport));
        }
        if attr_type == STUN_ATTR_MAPPED_ADDRESS && attr_len >= 8 && val[1] == 0x01 {
            let port = u16::from_be_bytes([val[2], val[3]]);
            let ip = Ipv4Addr::new(val[4], val[5], val[6], val[7]);
            fallback_mapped = Some(SocketAddrV4::new(ip, port));
        }

        // STUN attributes are padded to 4-byte boundaries
        let padded = (attr_len + 3) & !3;
        offset = offset.saturating_add(padded);
    }

    fallback_mapped
}

/// Sends an RFC 5389 STUN Binding Request on `socket` to `server` (up to 2 fast tries
/// to tolerate single-packet Wi-Fi loss) and awaits the mapped address.
async fn stun_query_one(socket: &TokioUdpSocket, server: &str) -> Option<SocketAddrV4> {
    let addrs = tokio::net::lookup_host(server).await.ok()?;
    let target = addrs.into_iter().find(|a| a.is_ipv4())?;

    let mut recv_buf = [0u8; 512];
    for _attempt in 0..2 {
        let mut tx_id = [0u8; 12];
        rand::thread_rng().fill_bytes(&mut tx_id);
        let req = build_stun_binding_request(tx_id);

        if socket.send_to(&req, target).await.is_err() {
            return None;
        }

        let deadline = tokio::time::Instant::now() + Duration::from_millis(950);
        loop {
            let remaining = deadline.saturating_duration_since(tokio::time::Instant::now());
            if remaining.is_zero() {
                break;
            }
            match tokio::time::timeout(remaining, socket.recv_from(&mut recv_buf)).await {
                Ok(Ok((n, _from))) => {
                    if let Some(mapped) = parse_stun_binding_response(&recv_buf[..n], &tx_id) {
                        return Some(mapped);
                    }
                }
                _ => break,
            }
        }
    }
    None
}

/// Runs a dual-server RFC 5389 STUN probe from a single local UDP socket (zero website dependency)
/// to determine the true external Public IPv4 and whether the NAT is Endpoint-Independent Cone
/// (WebRTC P2P friendly) or Symmetric.
pub async fn probe_stun_nat() -> Option<StunObservation> {
    let socket = TokioUdpSocket::bind("0.0.0.0:0").await.ok()?;
    let first = stun_query_one(&socket, "stun.cloudflare.com:3478").await;
    let second = match stun_query_one(&socket, "stun.l.google.com:19302").await {
        Some(res) => Some(res),
        None => stun_query_one(&socket, "stun1.l.google.com:19302").await,
    };

    match (first, second) {
        (Some(a), Some(b)) => Some(StunObservation {
            external_ip: *a.ip(),
            mapped_port_primary: a.port(),
            mapped_port_secondary: Some(b.port()),
            endpoint_independent: a.ip() == b.ip() && a.port() == b.port(),
        }),
        (Some(a), None) | (None, Some(a)) => Some(StunObservation {
            external_ip: *a.ip(),
            mapped_port_primary: a.port(),
            mapped_port_secondary: None,
            endpoint_independent: true,
        }),
        (None, None) => None,
    }
}

/// Lightweight 20-byte single-STUN public IPv4 check used by the background Wi-Fi watcher
/// to detect ISP WAN IPv4 rotation even when the laptop stays on the same Wi-Fi router.
pub async fn probe_quick_public_ipv4() -> Option<Ipv4Addr> {
    let socket = TokioUdpSocket::bind("0.0.0.0:0").await.ok()?;
    if let Some(mapped) = stun_query_one(&socket, "stun.cloudflare.com:3478").await {
        return Some(*mapped.ip());
    }
    stun_query_one(&socket, "stun.l.google.com:19302")
        .await
        .map(|mapped| *mapped.ip())
}

/// Detects the default IPv4 gateway address (Linux reads `/proc/net/route`, other platforms infer LAN `.1`).
pub fn detect_default_gateway_ipv4() -> Option<Ipv4Addr> {
    #[cfg(target_os = "linux")]
    {
        if let Ok(content) = std::fs::read_to_string("/proc/net/route") {
            for line in content.lines().skip(1) {
                let cols: Vec<&str> = line.split_whitespace().collect();
                if cols.len() >= 3 && cols[1] == "00000000" {
                    if let Ok(gw_le) = u32::from_str_radix(cols[2], 16) {
                        let ip = Ipv4Addr::from(gw_le.to_be_bytes().into_iter().rev().collect::<Vec<u8>>().try_into().unwrap_or([0, 0, 0, 0]));
                        if !ip.is_unspecified() {
                            return Some(ip);
                        }
                    }
                }
            }
        }
    }

    let local = detect_local_ipv4().ok()?;
    let o = local.octets();
    Some(Ipv4Addr::new(o[0], o[1], o[2], 1))
}

/// Builds a 12-byte RFC 6886 NAT-PMP port mapping request packet.
pub fn build_nat_pmp_map_request(opcode: u8, internal_port: u16, external_port: u16, lifetime_secs: u32) -> [u8; 12] {
    let mut pkt = [0u8; 12];
    pkt[0] = NAT_PMP_VERSION;
    pkt[1] = opcode;
    // bytes 2..4 reserved = 0
    pkt[4..6].copy_from_slice(&internal_port.to_be_bytes());
    pkt[6..8].copy_from_slice(&external_port.to_be_bytes());
    pkt[8..12].copy_from_slice(&lifetime_secs.to_be_bytes());
    pkt
}

/// Parses a 16-byte RFC 6886 NAT-PMP mapping response; returns the granted external port if result == 0.
pub fn parse_nat_pmp_map_response(pkt: &[u8], expected_opcode: u8) -> Option<u16> {
    if pkt.len() < 16 {
        return None;
    }
    if pkt[0] != NAT_PMP_VERSION || pkt[1] != (expected_opcode | 0x80) {
        return None;
    }
    let result_code = u16::from_be_bytes([pkt[2], pkt[3]]);
    if result_code != 0 {
        return None;
    }
    let ext_port = u16::from_be_bytes([pkt[10], pkt[11]]);
    Some(ext_port)
}

async fn nat_pmp_get_external_ip(socket: &TokioUdpSocket, gw: SocketAddr) -> Option<Ipv4Addr> {
    let req = [NAT_PMP_VERSION, NAT_PMP_OP_PUBLIC_ADDR];
    socket.send_to(&req, gw).await.ok()?;
    let mut buf = [0u8; 64];
    let (n, _) = tokio::time::timeout(Duration::from_millis(900), socket.recv_from(&mut buf))
        .await
        .ok()?
        .ok()?;
    if n < 12 || buf[0] != NAT_PMP_VERSION || buf[1] != (NAT_PMP_OP_PUBLIC_ADDR | 0x80) {
        return None;
    }
    let result_code = u16::from_be_bytes([buf[2], buf[3]]);
    if result_code != 0 {
        return None;
    }
    Some(Ipv4Addr::new(buf[8], buf[9], buf[10], buf[11]))
}

async fn nat_pmp_map_port(
    socket: &TokioUdpSocket,
    gw: SocketAddr,
    opcode: u8,
    port: u16,
    lifetime_secs: u32,
) -> bool {
    let req = build_nat_pmp_map_request(opcode, port, port, lifetime_secs);
    if socket.send_to(&req, gw).await.is_err() {
        return false;
    }
    let mut buf = [0u8; 64];
    match tokio::time::timeout(Duration::from_millis(900), socket.recv_from(&mut buf)).await {
        Ok(Ok((n, _))) => parse_nat_pmp_map_response(&buf[..n], opcode).is_some(),
        _ => false,
    }
}

/// Attempts RFC 6886 NAT-PMP port mapping directly against the default LAN router on UDP `:5351`.
pub async fn map_nat_pmp_ports(
    java_port: u16,
    bedrock_port: Option<u16>,
) -> Option<NatPmpLeaseResult> {
    let gw_ip = detect_default_gateway_ipv4()?;
    let gw = SocketAddr::new(IpAddr::V4(gw_ip), NAT_PMP_PORT);
    let socket = TokioUdpSocket::bind("0.0.0.0:0").await.ok()?;

    let external_ip = nat_pmp_get_external_ip(&socket, gw).await?;
    let java_tcp_mapped = nat_pmp_map_port(&socket, gw, NAT_PMP_OP_MAP_TCP, java_port, 7200).await;

    let mut bedrock_udp_mapped = false;
    let mut bedrock_tcp_mapped = false;
    let mut webrtc_udp_mapped = false;

    if let Some(bport) = bedrock_port {
        bedrock_udp_mapped =
            nat_pmp_map_port(&socket, gw, NAT_PMP_OP_MAP_UDP, bport, 7200).await;
        if bport != java_port {
            bedrock_tcp_mapped =
                nat_pmp_map_port(&socket, gw, NAT_PMP_OP_MAP_TCP, bport, 7200).await;
        }
        let webrtc_port = compute_webrtc_port(bport);
        if webrtc_port != bport {
            webrtc_udp_mapped =
                nat_pmp_map_port(&socket, gw, NAT_PMP_OP_MAP_UDP, webrtc_port, 7200).await;
        }
    }

    Some(NatPmpLeaseResult {
        gateway: gw_ip,
        external_ip,
        java_tcp_mapped,
        bedrock_udp_mapped,
        bedrock_tcp_mapped,
        webrtc_udp_mapped,
    })
}

/// Releases previously created NAT-PMP mappings (lifetime = 0 per RFC 6886).
pub async fn unmap_nat_pmp_ports(java_port: u16, bedrock_port: Option<u16>) {
    let Some(gw_ip) = detect_default_gateway_ipv4() else {
        return;
    };
    let gw = SocketAddr::new(IpAddr::V4(gw_ip), NAT_PMP_PORT);
    let Ok(socket) = TokioUdpSocket::bind("0.0.0.0:0").await else {
        return;
    };
    let _ = nat_pmp_map_port(&socket, gw, NAT_PMP_OP_MAP_TCP, java_port, 0).await;
    if let Some(bport) = bedrock_port {
        let _ = nat_pmp_map_port(&socket, gw, NAT_PMP_OP_MAP_UDP, bport, 0).await;
        if bport != java_port {
            let _ = nat_pmp_map_port(&socket, gw, NAT_PMP_OP_MAP_TCP, bport, 0).await;
        }
        let webrtc_port = compute_webrtc_port(bport);
        if webrtc_port != bport {
            let _ = nat_pmp_map_port(&socket, gw, NAT_PMP_OP_MAP_UDP, webrtc_port, 0).await;
        }
    }
}

/// Performs full autonomous zero-website network discovery & router port mapping:
/// 1. Dual-server RFC 5389 STUN probe (external Public IPv4 + NAT type)
/// 2. Global Unicast IPv6 detection
/// 3. UPnP IGD port forwarding (with automatic RFC 6886 NAT-PMP fallback)
/// 4. CGNAT / Double-NAT classification (router WAN IP vs STUN IP)
pub async fn discover_and_map_direct(
    java_port: u16,
    bedrock_port: Option<u16>,
) -> DirectNetworkReport {
    let local_lan_ip = detect_local_ipv4().ok();
    let global_ipv6 = detect_global_ipv6();

    let (stun_obs, upnp_res) = tokio::join!(
        probe_stun_nat(),
        map_upnp_ports(java_port, bedrock_port)
    );

    let stun_public_ip = stun_obs.as_ref().map(|s| s.external_ip);
    let stun_endpoint_independent = stun_obs.as_ref().map(|s| s.endpoint_independent);

    let (
        upnp_lan_ip,
        router_wan_ip,
        mapper_used,
        java_tcp_mapped,
        bedrock_udp_mapped,
        bedrock_tcp_mapped,
        webrtc_udp_mapped,
    ) = match upnp_res {
        Ok(lease) if lease.java_tcp_mapped || lease.bedrock_udp_mapped => (
            Some(lease.local_ip),
            lease
                .external_ip
                .parse::<Ipv4Addr>()
                .ok()
                .filter(|ip| !ip.is_unspecified()),
            Some("UPnP IGD".to_string()),
            lease.java_tcp_mapped,
            lease.bedrock_udp_mapped,
            lease.bedrock_tcp_mapped,
            lease.webrtc_udp_mapped,
        ),
        _ => match map_nat_pmp_ports(java_port, bedrock_port).await {
            Some(pmp) if pmp.java_tcp_mapped || pmp.bedrock_udp_mapped => (
                None,
                Some(pmp.external_ip).filter(|ip| !ip.is_unspecified()),
                Some("NAT-PMP".to_string()),
                pmp.java_tcp_mapped,
                pmp.bedrock_udp_mapped,
                pmp.bedrock_tcp_mapped,
                pmp.webrtc_udp_mapped,
            ),
            _ => (None, None, None, false, false, false, false),
        },
    };

    let is_cgnat = match (router_wan_ip, stun_public_ip) {
        (Some(wan), Some(stun)) => is_private_or_cgnat_ipv4(wan) || wan != stun,
        (Some(wan), None) => is_private_or_cgnat_ipv4(wan),
        (None, Some(stun)) => is_private_or_cgnat_ipv4(stun),
        (None, None) => false,
    };

    let nat_topology = if java_tcp_mapped && !is_cgnat && router_wan_ip.is_some() {
        NatTopology::DirectPublic
    } else if is_cgnat {
        // Endpoint-Independent Cone CGNAT (same external port across STUN servers, e.g. IndiHome FiberHome)
        // supports WebRTC STUN hole-punching & Warden NXS assisted joins cleanly — never mislabel as Symmetric NAT!
        if stun_endpoint_independent == Some(true) {
            NatTopology::CgnatConeP2p
        } else {
            NatTopology::SymmetricOrCgnat
        }
    } else if stun_endpoint_independent == Some(true) {
        NatTopology::EndpointIndependentCone
    } else if stun_endpoint_independent == Some(false) {
        NatTopology::SymmetricOrCgnat
    } else {
        NatTopology::Unknown
    };

    DirectNetworkReport {
        local_lan_ip: upnp_lan_ip.or(local_lan_ip),
        stun_public_ip,
        router_wan_ip,
        global_ipv6,
        nat_topology,
        mapper_used,
        java_tcp_mapped,
        bedrock_udp_mapped,
        bedrock_tcp_mapped,
        webrtc_udp_mapped,
        is_cgnat,
        stun_endpoint_independent,
    }
}

/// Computes the exact list of `bedrock.signaling.advertise-addresses` entries to write into Geyser `config.yml`:
/// 1. If an explicit UDP relay endpoint is provided (Playit Free UDP Booster or Custom UDP Forward/VPS),
///    always advertise it (plus Global IPv6 if present) so Cellular 4G/5G Symmetric NAT clients bypass CGNAT cleanly.
/// 2. Else if UPnP/NAT-PMP mapped the WebRTC UDP port on a non-CGNAT Public IPv4, advertise `<public_ip>:<webrtc_port>`
///    (plus Global IPv6 if present) for 0-relay direct access from Cellular 4G/5G and every network worldwide.
/// 3. Else (CGNAT / unmapped router in AutoP2p mode), return empty `Vec` so Geyser keeps `stun-discovery: true`
///    and `assisted-joins: true` (allowing LAN + Cone-to-Cone Wi-Fi + IPv6 STUN discovery without blocking IPv4 STUN).
pub fn build_geyser_advertise_addresses(
    report: Option<&DirectNetworkReport>,
    webrtc_port: u16,
    explicit_udp_relay: Option<&str>,
) -> Vec<String> {
    let mut out = Vec::new();

    if let Some(raw_relay) = explicit_udp_relay.map(str::trim).filter(|s| !s.is_empty()) {
        let normalized = normalize_endpoint_string(raw_relay);
        if !normalized.is_empty() {
            out.push(normalized);
        }
        if let Some(v6) = report.and_then(|r| r.global_ipv6) {
            let v6_ep = format!("[{v6}]:{webrtc_port}");
            if !out.contains(&v6_ep) {
                out.push(v6_ep);
            }
        }
        return out;
    }

    if let Some(rep) = report {
        let public_v4 = rep.stun_public_ip.or(rep.router_wan_ip);
        if let Some(ip) = public_v4 {
            if !rep.is_cgnat && rep.webrtc_udp_mapped {
                out.push(format!("{ip}:{webrtc_port}"));
                if let Some(v6) = rep.global_ipv6 {
                    out.push(format!("[{v6}]:{webrtc_port}"));
                }
            }
        }
    }

    out
}

/// Strips optional URL schemes (`udp://`, `http://`, `https://`) and trailing slashes from an endpoint.
pub fn normalize_endpoint_string(raw: &str) -> String {
    let trimmed = raw.trim();
    let without_scheme = trimmed
        .strip_prefix("udp://")
        .or_else(|| trimmed.strip_prefix("tcp://"))
        .or_else(|| trimmed.strip_prefix("https://"))
        .or_else(|| trimmed.strip_prefix("http://"))
        .unwrap_or(trimmed);
    without_scheme.trim_end_matches('/').trim().to_string()
}

/// Resolves a hostname-based UDP relay endpoint (e.g. `foo.gl.at.ply.gg:51234`) to a literal
/// `IPv4:port` string when DNS succeeds, because WebRTC ICE candidates work most reliably across
/// mobile cellular carriers (iOS/Android 4G/5G) when given numeric IP addresses.
pub async fn resolve_advertise_endpoint(raw: &str) -> String {
    let clean = normalize_endpoint_string(raw);
    let Some((host, port_str)) = clean.rsplit_once(':') else {
        return clean;
    };
    let Ok(port) = port_str.parse::<u16>() else {
        return clean;
    };
    if host.parse::<Ipv4Addr>().is_ok() || host.starts_with('[') {
        return format!("{host}:{port}");
    }
    if let Ok(Ok(addrs)) =
        tokio::time::timeout(Duration::from_secs(3), tokio::net::lookup_host((host, port))).await
    {
        if let Some(v4) = addrs.into_iter().find_map(|sa| match sa {
            SocketAddr::V4(v4) => Some(v4),
            SocketAddr::V6(_) => None,
        }) {
            return format!("{}:{}", v4.ip(), v4.port());
        }
    }
    format!("{host}:{port}")
}

/// Checks non-invasively whether Linux UFW firewall is enabled and may block inbound WebRTC UDP.
/// Requires zero root permissions and never blocks on subprocess execution.
pub fn detect_local_firewall_warning(webrtc_port: u16) -> Option<String> {
    #[cfg(target_os = "linux")]
    {
        if let Ok(conf) = std::fs::read_to_string("/etc/ufw/ufw.conf") {
            let enabled = conf
                .lines()
                .any(|l| l.trim().eq_ignore_ascii_case("ENABLED=yes"));
            if enabled {
                if let Ok(rules) = std::fs::read_to_string("/etc/ufw/user.rules") {
                    let needle = format!("--dport {webrtc_port}");
                    if rules.contains(&needle) {
                        return None;
                    }
                }
                return Some(format!(
                    "Firewall UFW aktif di Linux — pastikan UDP {webrtc_port} dibuka agar Bedrock dari luar Wi-Fi tidak terblokir: sudo ufw allow {webrtc_port}/udp"
                ));
            }
        }
    }
    #[cfg(not(target_os = "linux"))]
    let _ = webrtc_port;
    None
}

/// Produces a concise Indonesian NAT warning ONLY when a server is genuinely behind a strict
/// port-randomizing Symmetric NAT without Global IPv6 (or an unmapped non-Cone router without IPv6)
/// and has no explicit Bedrock UDP relay configured.
///
/// Endpoint-Independent Cone NAT (including Cone CGNAT like IndiHome FiberHome) and Global IPv6
/// networks pass Geyser Warden NXS P2P directly (`NXS: IPv4 is available for player connections`),
/// so they must NOT display a false-positive yellow warning; Warden's live probe will confirm
/// connectivity or report an actual failure if one occurs.
pub fn build_bedrock_nat_warning(
    report: &DirectNetworkReport,
    webrtc_port: u16,
    advertised: &[String],
) -> Option<String> {
    if !advertised.is_empty() {
        return None;
    }

    match report.nat_topology {
        NatTopology::DirectPublic
        | NatTopology::EndpointIndependentCone
        | NatTopology::CgnatConeP2p => None,
        NatTopology::SymmetricOrCgnat => {
            if report.global_ipv6.is_some() {
                None
            } else {
                Some(format!(
                    "Strict Symmetric CGNAT terdeteksi (IP router berbeda dari IP publik {} tanpa IPv6). Pemain Java 100% aman dan Bedrock 1 Wi-Fi lancar, namun HP data seluler 4G/5G dapat terkena error 'Door (InitialConnection-83)' pada UDP {}. Aktifkan 1-Klik 'Bedrock CGNAT Booster' di tab Network!",
                    report
                        .stun_public_ip
                        .map(|ip| ip.to_string())
                        .unwrap_or_else(|| "internet".into()),
                    webrtc_port
                ))
            }
        }
        NatTopology::Unknown => {
            if !report.webrtc_udp_mapped && report.global_ipv6.is_none() {
                Some(format!(
                    "Router tidak merespons UPnP/NAT-PMP untuk UDP {}. Pemain 1 Wi-Fi lancar, namun HP data seluler 4G/5G bisa terkena error 'Door'. Aktifkan UPnP/IPv6 di router atau nyalakan 1-Klik 'Bedrock CGNAT Booster' di tab Network.",
                    webrtc_port
                ))
            } else {
                None
            }
        }
    }
}

