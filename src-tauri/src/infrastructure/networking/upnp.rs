use std::net::{IpAddr, SocketAddr, UdpSocket};
use std::time::Duration;

use igd_next::aio::tokio::search_gateway;
use igd_next::{PortMappingProtocol, SearchOptions};

use crate::domain::error::{DomainError, DomainResult};

#[derive(Debug, Clone)]
pub struct UpnpLeaseResult {
    pub local_ip: std::net::Ipv4Addr,
    pub external_ip: String,
    pub java_tcp_mapped: bool,
    pub bedrock_udp_mapped: bool,
    pub bedrock_tcp_mapped: bool,
    pub webrtc_udp_mapped: bool,
}

async fn add_port_force_replace(
    gateway: &igd_next::aio::Gateway<igd_next::aio::tokio::Tokio>,
    proto: PortMappingProtocol,
    port: u16,
    target: SocketAddr,
    lease_secs: u32,
    desc: &str,
) -> bool {
    if gateway
        .add_port(proto, port, target, lease_secs, desc)
        .await
        .is_ok()
    {
        return true;
    }
    // Some ISP ONT routers (FiberHome/ZTE/Huawei) return UPnP error 718 (ConflictInMappingEntry)
    // when updating a port previously leased to an older DHCP LAN IP after Wi-Fi reconnects.
    // Remove the stale lease first and retry once cleanly.
    let _ = gateway.remove_port(proto, port).await;
    gateway
        .add_port(proto, port, target, lease_secs, desc)
        .await
        .is_ok()
}

pub fn detect_local_ipv4() -> DomainResult<std::net::Ipv4Addr> {
    let sock = UdpSocket::bind("0.0.0.0:0")
        .map_err(|e| DomainError::Network(format!("Failed binding probe socket: {e}")))?;
    if sock.connect("1.1.1.1:80").is_err() {
        sock.connect("8.8.8.8:80")
            .map_err(|e| DomainError::Network(format!("Failed detecting default route IP: {e}")))?;
    }
    match sock
        .local_addr()
        .map_err(|e| DomainError::Network(format!("Failed reading local socket address: {e}")))?
        .ip()
    {
        IpAddr::V4(v4) => Ok(v4),
        IpAddr::V6(_) => Err(DomainError::Network(
            "UPnP IGD requires an IPv4 LAN interface".into(),
        )),
    }
}

/// Computes the dedicated Geyser NetherNet WebRTC UDP port matching `config_patcher::patch_geyser_yaml`.
pub fn compute_webrtc_port(bedrock_port: u16) -> u16 {
    if bedrock_port <= 65435 {
        bedrock_port + 100
    } else {
        bedrock_port.saturating_sub(100)
    }
}

/// Attempts automatic UPnP IGD port mapping for Java TCP, Bedrock RakNet UDP,
/// Bedrock NetherNet built-in HTTP signaling TCP, and Bedrock WebRTC UDP ports.
pub async fn map_upnp_ports(
    java_port: u16,
    bedrock_port: Option<u16>,
) -> DomainResult<UpnpLeaseResult> {
    let local_ip = detect_local_ipv4()?;
    let lan_options = SearchOptions {
        bind_addr: SocketAddr::new(IpAddr::V4(local_ip), 0),
        timeout: Some(Duration::from_secs(3)),
        ..Default::default()
    };

    let gateway = match search_gateway(lan_options).await {
        Ok(gw) => gw,
        Err(_) => {
            let fallback_options = SearchOptions {
                timeout: Some(Duration::from_secs(3)),
                ..Default::default()
            };
            search_gateway(fallback_options)
                .await
                .map_err(|e| DomainError::Network(format!("No UPnP IGD router detected: {e}")))?
        }
    };

    let external_ip = gateway
        .get_external_ip()
        .await
        .map(|ip| ip.to_string())
        .unwrap_or_else(|_| "unknown".to_string());

    let java_addr = SocketAddr::new(IpAddr::V4(local_ip), java_port);
    let java_tcp_mapped = add_port_force_replace(
        &gateway,
        PortMappingProtocol::TCP,
        java_port,
        java_addr,
        7200,
        "AetherCore Minecraft Java",
    )
    .await;

    let mut bedrock_udp_mapped = false;
    let mut bedrock_tcp_mapped = false;
    let mut webrtc_udp_mapped = false;

    if let Some(bport) = bedrock_port {
        let bedrock_addr = SocketAddr::new(IpAddr::V4(local_ip), bport);
        bedrock_udp_mapped = add_port_force_replace(
            &gateway,
            PortMappingProtocol::UDP,
            bport,
            bedrock_addr,
            7200,
            "AetherCore Bedrock RakNet UDP",
        )
        .await;

        if bport != java_port {
            bedrock_tcp_mapped = add_port_force_replace(
                &gateway,
                PortMappingProtocol::TCP,
                bport,
                bedrock_addr,
                7200,
                "AetherCore Bedrock Signaling TCP",
            )
            .await;
        }

        let webrtc_port = compute_webrtc_port(bport);
        if webrtc_port != bport {
            let webrtc_addr = SocketAddr::new(IpAddr::V4(local_ip), webrtc_port);
            webrtc_udp_mapped = add_port_force_replace(
                &gateway,
                PortMappingProtocol::UDP,
                webrtc_port,
                webrtc_addr,
                7200,
                "AetherCore Bedrock WebRTC UDP",
            )
            .await;
        }
    }

    Ok(UpnpLeaseResult {
        local_ip,
        external_ip,
        java_tcp_mapped,
        bedrock_udp_mapped,
        bedrock_tcp_mapped,
        webrtc_udp_mapped,
    })
}

/// Releases previously created UPnP IGD port mappings cleanly.
pub async fn unmap_upnp_ports(java_port: u16, bedrock_port: Option<u16>) {
    let options = SearchOptions {
        timeout: Some(Duration::from_secs(2)),
        ..Default::default()
    };
    if let Ok(gateway) = search_gateway(options).await {
        let _ = gateway
            .remove_port(PortMappingProtocol::TCP, java_port)
            .await;
        if let Some(bport) = bedrock_port {
            let _ = gateway
                .remove_port(PortMappingProtocol::UDP, bport)
                .await;
            if bport != java_port {
                let _ = gateway
                    .remove_port(PortMappingProtocol::TCP, bport)
                    .await;
            }
            let webrtc_port = compute_webrtc_port(bport);
            if webrtc_port != bport {
                let _ = gateway
                    .remove_port(PortMappingProtocol::UDP, webrtc_port)
                    .await;
            }
        }
    }
}
