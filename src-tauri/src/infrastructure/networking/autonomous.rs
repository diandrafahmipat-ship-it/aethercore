use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;

use tokio::sync::{watch, RwLock};

use crate::domain::server::NetworkMode;
use crate::domain::telemetry::TunnelStatus;
use crate::infrastructure::networking::nat::{
    build_bedrock_nat_warning, detect_local_firewall_warning, discover_and_map_direct,
    map_nat_pmp_ports, unmap_nat_pmp_ports, DirectNetworkReport,
};
use crate::infrastructure::networking::quiclime::{start_quiclime_tunnel, QuiclimeHandle};
use crate::infrastructure::networking::upnp::{
    compute_webrtc_port, map_upnp_ports, unmap_upnp_ports,
};
use crate::infrastructure::providers::http::HttpClient;

/// Unified handle for `NetworkMode::AetherDirect` (Zero-Website Autonomous Public Engine):
/// - Pre-flight UPnP IGD / RFC 6886 NAT-PMP port mapping + 25-minute 24/7 lease renewal
/// - Pure-Rust RFC 5389 STUN external IP & NAT topology analyzer + Global IPv6 discovery
/// - Embedded pure-Rust QUIClime (`quinn`) lowest-latency regional edge for Java/TLauncher/Rust
/// - Live Geyser NetherNet WebRTC (`*.wdn.gg:443`) endpoint receiver + optional CGNAT UDP Booster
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
    /// registers anonymously (`*.wdn.gg:443`).
    pub async fn set_nethernet_bedrock_endpoint(&self, host: String, port: u16) {
        let snapshot = {
            let mut st = self.status.write().await;
            st.bedrock_host = Some(host);
            st.bedrock_port = Some(port);
            if st.bedrock_advertised_endpoints.is_empty() {
                st.bedrock_transport = Some("NetherNet Direct WebRTC P2P (HTTPS :443)".to_string());
            } else {
                st.bedrock_transport = Some(format!(
                    "NetherNet 4G/5G Ready (UDP -> {})",
                    st.bedrock_advertised_endpoints.join(", ")
                ));
            }
            st.active = true;
            st.clone()
        };
        (self.on_update)(snapshot);
    }

    /// Records a live Warden NXS UDP connectivity warning (e.g. `vin1`/`lim1` check failed -> `Door`).
    pub async fn set_bedrock_nat_warning(&self, warning: Option<String>) {
        let snapshot = {
            let mut st = self.status.write().await;
            st.bedrock_nat_warning = warning;
            st.clone()
        };
        (self.on_update)(snapshot);
    }

    /// Updates the active Geyser `advertise-addresses` list and clears CGNAT warnings when backed
    /// by a reachable public UDP relay or mapped direct endpoint.
    pub async fn set_bedrock_advertised_endpoints(
        &self,
        endpoints: Vec<String>,
        transport_label: Option<String>,
    ) {
        let snapshot = {
            let mut st = self.status.write().await;
            st.bedrock_advertised_endpoints = endpoints.clone();
            if !endpoints.is_empty() {
                st.bedrock_nat_warning = None;
                st.claim_url = None;
            }
            if let Some(label) = transport_label {
                st.bedrock_transport = Some(label);
            }
            st.clone()
        };
        (self.on_update)(snapshot);
    }

    /// Exposes a Playit claim/setup URL while Hybrid Bedrock CGNAT Booster awaits one-time setup.
    pub async fn set_bedrock_booster_claim(
        &self,
        claim_url: Option<String>,
        transport_hint: Option<String>,
    ) {
        let snapshot = {
            let mut st = self.status.write().await;
            st.claim_url = claim_url;
            if let Some(hint) = transport_hint {
                st.bedrock_transport = Some(hint);
            }
            st.clone()
        };
        (self.on_update)(snapshot);
    }

    /// Refreshes NAT/UPnP discovery state into the live `TunnelStatus` snapshot.
    pub async fn apply_nat_report(&self, report: &DirectNetworkReport, advertised: Vec<String>) {
        let public_ipv4 = report.stun_public_ip.or(report.router_wan_ip);
        let direct_usable_ipv4 = if report.java_tcp_mapped && !report.is_cgnat {
            public_ipv4
        } else {
            None
        };
        let webrtc_port = self.bedrock_port.map(compute_webrtc_port);
        let fw_warn = webrtc_port.and_then(detect_local_firewall_warning);
        let nat_warn = webrtc_port.and_then(|wp| build_bedrock_nat_warning(report, wp, &advertised));

        let snapshot = {
            let mut guard = self.status.write().await;
            guard.public_ip = public_ipv4.map(|ip| ip.to_string());
            guard.nat_type = Some(report.nat_topology.display_label().to_string());
            guard.upnp_mapped = report.java_tcp_mapped || report.bedrock_udp_mapped || report.webrtc_udp_mapped;
            guard.bedrock_webrtc_port = webrtc_port;
            guard.firewall_warning = fw_warn;
            if !advertised.is_empty() {
                guard.bedrock_advertised_endpoints = advertised;
                guard.bedrock_nat_warning = None;
            } else {
                guard.bedrock_nat_warning = nat_warn;
            }

            if let Some(ipv6) = report.global_ipv6 {
                guard.direct_ipv6_endpoint = Some(format!("[{ipv6}]:{}", self.java_port));
            }

            if let Some(ip) = direct_usable_ipv4 {
                let direct_ep = format!("{ip}:{}", self.java_port);
                guard.direct_java_endpoint = Some(direct_ep.clone());
                // Verified 0-Relay Direct Public IPv4 ALWAYS takes priority over overseas QUIC relays
                // to guarantee lowest possible latency and zero double-hop lag!
                guard.java_endpoint = Some(direct_ep);
                guard.active = true;
                if let Some(mapper) = &report.mapper_used {
                    guard.relay_region = Some(format!("Direct IPv4 · {mapper} (0 Relay)"));
                    guard.message = format!(
                        "AetherNet Direct Public IPv4 aktif via {mapper} (0 Relay — latensi minimum)"
                    );
                }
            }

            if let (Some(ip), Some(bport)) = (public_ipv4, self.bedrock_port) {
                if !report.is_cgnat && (report.bedrock_udp_mapped || report.webrtc_udp_mapped) {
                    guard.direct_bedrock_host = Some(ip.to_string());
                    guard.direct_bedrock_port = Some(bport);
                    if guard.bedrock_host.is_none() {
                        guard.bedrock_host = Some(ip.to_string());
                        guard.bedrock_port = Some(bport);
                        guard.bedrock_transport = Some("Direct IPv4 UDP + WebRTC (0 Relay)".to_string());
                    }
                }
            }

            guard.clone()
        };
        // Stop background QUIC relay when 0-Relay Direct Public IPv4 is confirmed active so zero
        // host uplink bandwidth or keepalive traffic is wasted.
        if direct_usable_ipv4.is_some() {
            self.quiclime.stop().await;
        }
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
/// If `preflight_nat` already verified non-CGNAT Direct Public IPv4 via UPnP/NAT-PMP (`0 Relay`),
/// Java connects directly at minimum latency without looping through an overseas QUIC relay.
/// Otherwise (ISP CGNAT / unmapped router), starts the embedded BBR-tuned QUIClime edge automatically.
#[allow(clippy::too_many_arguments)]
pub fn start_autonomous_network<F>(
    server_id: String,
    http: HttpClient,
    local_java_port: u16,
    local_bedrock_port: Option<u16>,
    preflight_nat: Option<DirectNetworkReport>,
    initial_advertised: Vec<String>,
    on_update: F,
) -> Arc<AutonomousNetworkHandle>
where
    F: Fn(TunnelStatus) + Send + Sync + 'static,
{
    let webrtc_port = local_bedrock_port.map(compute_webrtc_port);
    let fw_warn = webrtc_port.and_then(detect_local_firewall_warning);
    let preflight_direct_v4 = preflight_nat.as_ref().and_then(|r| {
        if r.java_tcp_mapped && !r.is_cgnat {
            r.stun_public_ip
                .or(r.router_wan_ip)
                .map(|ip| format!("{ip}:{local_java_port}"))
        } else {
            None
        }
    });
    let preflight_mapper = preflight_nat
        .as_ref()
        .and_then(|r| r.mapper_used.clone());

    let initial = TunnelStatus {
        server_id: server_id.clone(),
        mode: NetworkMode::AetherDirect,
        active: preflight_direct_v4.is_some(),
        claim_url: None,
        java_endpoint: preflight_direct_v4.clone(),
        bedrock_host: None,
        bedrock_port: local_bedrock_port,
        latency_ms: None,
        public_ip: preflight_nat
            .as_ref()
            .and_then(|r| r.stun_public_ip.or(r.router_wan_ip))
            .map(|ip| ip.to_string()),
        upnp_mapped: preflight_nat
            .as_ref()
            .is_some_and(|r| r.java_tcp_mapped || r.bedrock_udp_mapped || r.webrtc_udp_mapped),
        message: if let Some(ref mapper) = preflight_mapper {
            if preflight_direct_v4.is_some() {
                format!("AetherNet Direct Public IPv4 aktif via {mapper} (0 Relay — latensi minimum)")
            } else {
                "Mengaktifkan AetherNet Mandiri (BBR QUIC Edge tercepat)...".to_string()
            }
        } else {
            "Mengaktifkan AetherNet Mandiri (UPnP/STUN + BBR QUIC Edge tercepat)...".to_string()
        },
        relay_region: if preflight_direct_v4.is_some() {
            Some(format!(
                "Direct IPv4 · {} (0 Relay)",
                preflight_mapper.as_deref().unwrap_or("UPnP")
            ))
        } else {
            None
        },
        nat_type: preflight_nat
            .as_ref()
            .map(|r| r.nat_topology.display_label().to_string()),
        direct_java_endpoint: preflight_direct_v4.clone(),
        direct_ipv6_endpoint: preflight_nat
            .as_ref()
            .and_then(|r| r.global_ipv6)
            .map(|ip| format!("[{ip}]:{local_java_port}")),
        bedrock_transport: local_bedrock_port.map(|_| {
            if initial_advertised.is_empty() {
                "Menyiapkan Bedrock NetherNet P2P...".to_string()
            } else {
                format!("NetherNet 4G/5G Ready (UDP -> {})", initial_advertised.join(", "))
            }
        }),
        direct_bedrock_host: None,
        direct_bedrock_port: None,
        bedrock_nat_warning: preflight_nat.as_ref().and_then(|r| {
            webrtc_port.and_then(|wp| build_bedrock_nat_warning(r, wp, &initial_advertised))
        }),
        bedrock_advertised_endpoints: initial_advertised.clone(),
        bedrock_webrtc_port: webrtc_port,
        firewall_warning: fw_warn,
    };

    let status = Arc::new(RwLock::new(initial.clone()));
    let cb: Arc<dyn Fn(TunnelStatus) + Send + Sync> = Arc::new(on_update);
    let (stop_tx, stop_rx) = watch::channel(false);
    let stopped = Arc::new(AtomicBool::new(false));
    cb(initial);

    // 1. Start embedded pure-Rust BBR QUIClime edge ONLY when 0-Relay Direct Public IPv4 is not
    // already confirmed — never overwrite verified Direct Public IPv4 with an overseas relay!
    let quiclime = if preflight_direct_v4.is_some() {
        QuiclimeHandle::idle()
    } else {
        let st_q = Arc::clone(&status);
        let cb_q = Arc::clone(&cb);
        start_quiclime_tunnel(http, local_java_port, move |upd| {
            let st = Arc::clone(&st_q);
            let cb_inner = Arc::clone(&cb_q);
            tokio::spawn(async move {
                let snapshot = {
                    let mut guard = st.write().await;
                    // Never overwrite a verified 0-Relay Direct Public IPv4 endpoint with a relay!
                    if guard.direct_java_endpoint.is_some() {
                        return;
                    }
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
        })
    };

    let handle = Arc::new(AutonomousNetworkHandle {
        status,
        quiclime,
        stop_tx,
        stopped: Arc::clone(&stopped),
        java_port: local_java_port,
        bedrock_port: local_bedrock_port,
        on_update: cb,
    });

    // 2. Hydrate pre-flight NAT report (or discover concurrently if started manually) + 25m lease renewal
    let handle_nat = Arc::clone(&handle);
    let mut rx_nat = stop_rx;
    tokio::spawn(async move {
        let report = match preflight_nat {
            Some(pre) => pre,
            None => discover_and_map_direct(local_java_port, local_bedrock_port).await,
        };
        if stopped.load(Ordering::SeqCst) || *rx_nat.borrow() {
            return;
        }

        handle_nat.apply_nat_report(&report, initial_advertised).await;

        // Renew UPnP / NAT-PMP leases every 25 minutes for 24/7 stability if a router mapper succeeded
        if report.mapper_used.is_some() {
            let mut renew_interval = tokio::time::interval(Duration::from_secs(25 * 60));
            renew_interval.tick().await;
            loop {
                tokio::select! {
                    _ = renew_interval.tick() => {
                        if stopped.load(Ordering::SeqCst) || *rx_nat.borrow() {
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

    handle
}

