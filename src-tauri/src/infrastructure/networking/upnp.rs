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
}

fn detect_local_ipv4() -> DomainResult<std::net::Ipv4Addr> {
    let sock = UdpSocket::bind("0.0.0.0:0")
        .map_err(|e| DomainError::Network(format!("Failed binding probe socket: {e}")))?;
    sock.connect("8.8.8.8:80")
        .map_err(|e| DomainError::Network(format!("Failed detecting default route IP: {e}")))?;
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

/// Attempts automatic UPnP IGD port mapping for both Java TCP and Bedrock UDP ports.
pub async fn map_upnp_ports(
    java_port: u16,
    bedrock_port: Option<u16>,
) -> DomainResult<UpnpLeaseResult> {
    let local_ip = detect_local_ipv4()?;
    let options = SearchOptions {
        timeout: Some(Duration::from_secs(4)),
        ..Default::default()
    };

    let gateway = search_gateway(options)
        .await
        .map_err(|e| DomainError::Network(format!("No UPnP IGD router detected: {e}")))?;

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

    let bedrock_udp_mapped = if let Some(bport) = bedrock_port {
        let bedrock_addr = SocketAddr::new(IpAddr::V4(local_ip), bport);
        gateway
            .add_port(
                PortMappingProtocol::UDP,
                bport,
                bedrock_addr,
                7200,
                "AetherCore Minecraft Bedrock",
            )
            .await
            .is_ok()
    } else {
        false
    };

    Ok(UpnpLeaseResult {
        external_ip,
        java_tcp_mapped,
        bedrock_udp_mapped,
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
        }
    }
}
