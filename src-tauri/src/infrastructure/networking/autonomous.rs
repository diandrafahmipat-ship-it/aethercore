use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;

use tokio::sync::{watch, RwLock};

use crate::domain::server::NetworkMode;
use crate::domain::telemetry::TunnelStatus;
use crate::infrastructure::networking::nat::{
    discover_and_map_direct, map_nat_pmp_ports, unmap_nat_pmp_ports,
};
use crate::infrastructure::networking::quiclime::{start_quiclime_tunnel, QuiclimeHandle};
use crate::infrastructure::networking::upnp::{map_upnp_ports, unmap_upnp_ports};
use crate::infrastructure::providers::http::HttpClient;

/// Unified handle for `NetworkMode::AetherDirect` (Zero-Website Autonomous Public Engine):
/// - Direct UPnP IGD / RFC 6886 NAT-PMP port mapping + 25-minute 24/7 lease renewal
/// - Pure-Rust RFC 5389 STUN external IP & NAT topology analyzer + Global IPv6 discovery
/// - Embedded pure-Rust QUIClime (`quinn`) lowest-latency regional edge for Java/TLauncher/Rust
/// - Live Geyser NetherNet Direct WebRTC P2P (`*.wdn.gg:443`) endpoint receiver for Bedrock HP/PC
pub struct AutonomousNetworkHandle {
    pub status: Arc<RwLock<TunnelStatus>>,
    quiclime: Arc<QuiclimeHandle>,
    stop_tx: watch::Sender<bool>,
    stopped: Arc<AtomicBool>,
    java_port: u16,
    bedrock_port: Option<u16>,
    on_update: Arc<dyn Fn(TunnelStatus) + Send + Sync>,
}

impl AutonomousNetworkHandle {
    /// Updates the live Bedrock public endpoint when Geyser's built-in NetherNet NXS
    /// registers anonymously (zero website, direct WebRTC P2P UDP gameplay).
    pub async fn set_nethernet_bedrock_endpoint(&self, host: String, port: u16) {
        let snapshot = {
            let mut st = self.status.write().await;
            st.bedrock_host = Some(host);
            st.bedrock_port = Some(port);
            st.bedrock_transport = Some("NetherNet Direct WebRTC P2P (HTTPS :443)".to_string());
            st.active = true;
            st.clone()
        };
        (self.on_update)(snapshot);
    }

    pub async fn stop(&self) {
        self.stopped.store(true, Ordering::SeqCst);
        let _ = self.stop_tx.send(true);
        self.quiclime.stop().await;
        unmap_upnp_ports(self.java_port, self.bedrock_port).await;
        unmap_nat_pmp_ports(self.java_port, self.bedrock_port).await;
        let snapshot = {
            let mut st = self.status.write().await;
            st.active = false;
            st.message = "AetherNet Mandiri dihentikan".to_string();
            st.clone()
        };
        (self.on_update)(snapshot);
    }
}

/// Starts the zero-website autonomous public networking stack for a Minecraft server.
pub fn start_autonomous_network<F>(
    server_id: String,
    http: HttpClient,
    local_java_port: u16,
    local_bedrock_port: Option<u16>,
    on_update: F,
) -> Arc<AutonomousNetworkHandle>
where
    F: Fn(TunnelStatus) + Send + Sync + 'static,
{
    let initial = TunnelStatus {
        server_id: server_id.clone(),
        mode: NetworkMode::AetherDirect,
        active: false,
        claim_url: None,
        java_endpoint: None,
        bedrock_host: None,
        bedrock_port: local_bedrock_port,
        latency_ms: None,
        public_ip: None,
        upnp_mapped: false,
        message: "Mengaktifkan AetherNet Mandiri (UPnP/STUN + QUIC Edge tercepat)...".to_string(),
        relay_region: None,
        nat_type: None,
        direct_java_endpoint: None,
        direct_ipv6_endpoint: None,
        bedrock_transport: local_bedrock_port
            .map(|_| "Menyiapkan Bedrock NetherNet P2P...".to_string()),
        direct_bedrock_host: None,
        direct_bedrock_port: None,
    };

    let status = Arc::new(RwLock::new(initial.clone()));
    let cb: Arc<dyn Fn(TunnelStatus) + Send + Sync> = Arc::new(on_update);
    let (stop_tx, stop_rx) = watch::channel(false);
    let stopped = Arc::new(AtomicBool::new(false));
    cb(initial);

    // 1. Start embedded pure-Rust QUIClime ultra-low-latency Java/TLauncher/Rust edge immediately
    let st_q = Arc::clone(&status);
    let cb_q = Arc::clone(&cb);
    let quiclime = start_quiclime_tunnel(http, local_java_port, move |upd| {
        let st = Arc::clone(&st_q);
        let cb_inner = Arc::clone(&cb_q);
        tokio::spawn(async move {
            let snapshot = {
                let mut guard = st.write().await;
                if let Some(domain) = upd.domain {
                    guard.java_endpoint = Some(domain);
                }
                if let Some(edge) = upd.edge_label {
                    guard.relay_region = Some(edge);
                }
                if let Some(rtt) = upd.rtt_ms {
                    guard.latency_ms = Some(rtt);
                }
                if upd.active {
                    guard.active = true;
                    guard.message = upd.message;
                } else if !guard.upnp_mapped {
                    guard.message = upd.message;
                }
                guard.clone()
            };
            cb_inner(snapshot);
        });
    });

    // 2. Concurrently run Direct UPnP IGD / NAT-PMP / STUN / Global IPv6 discovery + 24/7 lease renewal
    let st_nat = Arc::clone(&status);
    let cb_nat = Arc::clone(&cb);
    let stopped_nat = Arc::clone(&stopped);
    let mut rx_nat = stop_rx;

    tokio::spawn(async move {
        let report = discover_and_map_direct(local_java_port, local_bedrock_port).await;
        if stopped_nat.load(Ordering::SeqCst) || *rx_nat.borrow() {
            return;
        }

        let public_ipv4 = report.stun_public_ip.or(report.router_wan_ip);
        let direct_usable_ipv4 = if report.java_tcp_mapped && !report.is_cgnat {
            public_ipv4
        } else {
            None
        };

        let snapshot = {
            let mut guard = st_nat.write().await;
            guard.public_ip = public_ipv4.map(|ip| ip.to_string());
            guard.nat_type = Some(report.nat_topology.display_label().to_string());
            guard.upnp_mapped = report.java_tcp_mapped || report.bedrock_udp_mapped;

            if let Some(ipv6) = report.global_ipv6 {
                guard.direct_ipv6_endpoint = Some(format!("[{ipv6}]:{local_java_port}"));
            }

            if let Some(ip) = direct_usable_ipv4 {
                guard.direct_java_endpoint = Some(format!("{ip}:{local_java_port}"));
                if guard.java_endpoint.is_none() {
                    guard.java_endpoint = Some(format!("{ip}:{local_java_port}"));
                }
                guard.active = true;
                if let Some(mapper) = &report.mapper_used {
                    if guard.relay_region.is_none() {
                        guard.message = format!(
                            "AetherNet Direct Public IPv4 aktif via {mapper} (0 Relay)"
                        );
                    }
                }
            }

            if let (Some(ip), Some(bport)) = (public_ipv4, local_bedrock_port) {
                if !report.is_cgnat && report.bedrock_udp_mapped {
                    guard.direct_bedrock_host = Some(ip.to_string());
                    guard.direct_bedrock_port = Some(bport);
                    if guard.bedrock_host.is_none() {
                        guard.bedrock_host = Some(ip.to_string());
                        guard.bedrock_port = Some(bport);
                        guard.bedrock_transport = Some("Direct IPv4 UDP (0 Relay)".to_string());
                    }
                }
            }

            guard.clone()
        };
        cb_nat(snapshot);

        // Renew UPnP / NAT-PMP leases every 25 minutes for 24/7 stability if a router mapper succeeded
        if report.mapper_used.is_some() {
            let mut renew_interval = tokio::time::interval(Duration::from_secs(25 * 60));
            renew_interval.tick().await;
            loop {
                tokio::select! {
                    _ = renew_interval.tick() => {
                        if stopped_nat.load(Ordering::SeqCst) || *rx_nat.borrow() {
                            break;
                        }
                        if map_upnp_ports(local_java_port, local_bedrock_port).await.is_err() {
                            let _ = map_nat_pmp_ports(local_java_port, local_bedrock_port).await;
                        }
                    }
                    _ = rx_nat.changed() => {
                        if *rx_nat.borrow() {
                            break;
                        }
                    }
                }
            }
        }
    });

    Arc::new(AutonomousNetworkHandle {
        status,
        quiclime,
        stop_tx,
        stopped,
        java_port: local_java_port,
        bedrock_port: local_bedrock_port,
        on_update: cb,
    })
}
