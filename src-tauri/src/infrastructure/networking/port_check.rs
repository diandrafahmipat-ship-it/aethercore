use std::net::{TcpListener, UdpSocket};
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
}

/// Checks whether local TCP and UDP ports are free to bind and optionally probes TCP latency to a remote endpoint.
pub async fn check_ports_and_latency(
    java_port: u16,
    bedrock_port: u16,
    probe_endpoint: Option<&str>,
) -> PortCheckReport {
    let java_tcp_available = TcpListener::bind(("0.0.0.0", java_port)).is_ok();
    let bedrock_udp_available = UdpSocket::bind(("0.0.0.0", bedrock_port)).is_ok();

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
