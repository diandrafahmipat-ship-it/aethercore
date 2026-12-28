use std::net::{IpAddr, SocketAddr, UdpSocket};
use std::time::Duration;

use igd_next::aio::tokio::search_gateway;
use igd_next::{PortMappingProtocol, SearchOptions};

use crate::domain::error::{DomainError, DomainResult};

#[derive(Debug, Clone)]
pub struct UpnpLeaseResult {
    pub external_ip: String,
    pub java_tcp_mapped: bool,
    pub bedrock_udp_mapped: bool,
    pub bedrock_tcp_mapped: bool,
    pub webrtc_udp_mapped: bool,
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
    let java_tcp_mapped = gateway
        .add_port(
            PortMappingProtocol::TCP,
            java_port,
            java_addr,
            7200,
            "AetherCore Minecraft Java",
        )
        .await
        .is_ok();

    let mut bedrock_udp_mapped = false;
    let mut bedrock_tcp_mapped = false;
    let mut webrtc_udp_mapped = false;

    if let Some(bport) = bedrock_port {
        let bedrock_addr = SocketAddr::new(IpAddr::V4(local_ip), bport);
        bedrock_udp_mapped = gateway
            .add_port(
                PortMappingProtocol::UDP,
                bport,
                bedrock_addr,
                7200,
                "AetherCore Bedrock RakNet UDP",
            )
            .await
            .is_ok();

        if bport != java_port {
            bedrock_tcp_mapped = gateway
                .add_port(
                    PortMappingProtocol::TCP,
                    bport,
                    bedrock_addr,
                    7200,
                    "AetherCore Bedrock Signaling TCP",
                )
                .await
                .is_ok();
        }

        let webrtc_port = compute_webrtc_port(bport);
        if webrtc_port != bport {
            let webrtc_addr = SocketAddr::new(IpAddr::V4(local_ip), webrtc_port);
            webrtc_udp_mapped = gateway
                .add_port(
                    PortMappingProtocol::UDP,
                    webrtc_port,
                    webrtc_addr,
                    7200,
                    "AetherCore Bedrock WebRTC UDP",
                )
                .await
                .is_ok();
        }
    }

    Ok(UpnpLeaseResult {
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
