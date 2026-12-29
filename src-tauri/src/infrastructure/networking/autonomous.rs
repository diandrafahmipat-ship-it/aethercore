use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;

use tokio::sync::{watch, Mutex, RwLock};

use crate::domain::server::NetworkMode;
use crate::domain::telemetry::TunnelStatus;
use crate::infrastructure::networking::nat::{
    build_bedrock_nat_warning, detect_local_firewall_warning, discover_and_map_direct,
    map_nat_pmp_ports, probe_quick_public_ipv4, unmap_nat_pmp_ports, DirectNetworkReport,
    NetworkFingerprint,
};
use crate::infrastructure::networking::quiclime::{start_quiclime_tunnel, QuiclimeHandle};
use crate::infrastructure::networking::upnp::{
    compute_webrtc_port, detect_local_ipv4, map_upnp_ports, unmap_upnp_ports,
};
use crate::infrastructure::providers::http::HttpClient;

/// Unified handle for `NetworkMode::AetherDirect` (Zero-Website Autonomous Public Engine):
/// - Pre-flight UPnP IGD / RFC 6886 NAT-PMP port mapping + 20-minute 24/7 lease renewal
/// - Real-time zero-traffic Wi-Fi / LAN / Gateway / IPv6 / Public-IPv4 change watcher (auto-rebind)
/// - Pure-Rust RFC 5389 STUN external IP & NAT topology analyzer + Global IPv6 discovery
/// - Embedded pure-Rust Cubic anti-bufferbloat QUIClime (`quinn`) lowest-latency regional edge for Java/TLauncher/Rust
/// - Live Geyser NetherNet WebRTC (`*.wdn.gg:443`) endpoint + Warden NXS verified status receiver
pub struct AutonomousNetworkHandle {
    pub status: Arc<RwLock<TunnelStatus>>,
    http: HttpClient,
    quiclime: Arc<Mutex<Arc<QuiclimeHandle>>>,
    stop_tx: watch::Sender<bool>,
    stopped: Arc<AtomicBool>,
    java_port: u16,
    bedrock_port: Option<u16>,
    on_update: Arc<dyn Fn(TunnelStatus) + Send + Sync>,
}

fn spawn_quiclime_wired(
    http: HttpClient,
    local_java_port: u16,
    status: Arc<RwLock<TunnelStatus>>,
    on_update: Arc<dyn Fn(TunnelStatus) + Send + Sync>,
) -> Arc<QuiclimeHandle> {
    start_quiclime_tunnel(http, local_java_port, move |upd| {
        let st = Arc::clone(&status);
        let cb_inner = Arc::clone(&on_update);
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
}

impl AutonomousNetworkHandle {
    /// Updates the live Bedrock public endpoint when Geyser's built-in NetherNet NXS
    /// registers anonymously (`*.wdn.gg:443`).
    pub async fn set_nethernet_bedrock_endpoint(&self, host: String, port: u16) {
        let snapshot = {
            let mut st = self.status.write().await;
            st.bedrock_host = Some(host);
            st.bedrock_port = Some(port);
            if !st.bedrock_advertised_endpoints.is_empty() {
                st.bedrock_transport = Some(format!(
                    "NetherNet 4G/5G Ready (UDP -> {})",
                    st.bedrock_advertised_endpoints.join(", ")
                ));
            } else if !st.bedrock_verified {
                st.bedrock_transport = Some("NetherNet Direct WebRTC P2P (HTTPS :443)".to_string());
            }
            st.active = true;
            st.clone()
        };
        (self.on_update)(snapshot);
    }

    /// Marks Bedrock global connectivity as verified by Geyser's Warden NXS live probe
    /// (`NXS: IPv4 is available for player connections` / `IPv6 is available`), immediately
    /// clearing any premature yellow CGNAT warning banner.
    pub async fn set_nethernet_verified(&self, protocol: String) {
        let snapshot = {
            let mut st = self.status.write().await;
            st.bedrock_verified = true;
            st.bedrock_nat_warning = None;
            if st.bedrock_advertised_endpoints.is_empty() {
                let prev = st.bedrock_transport.as_deref().unwrap_or("");
                let combined = if (prev.contains("IPv4") && protocol == "IPv6")
                    || (prev.contains("IPv6") && protocol == "IPv4")
                {
                    "NetherNet Verified Global (IPv4 + IPv6 P2P ✓)".to_string()
                } else {
                    format!("NetherNet Verified Global ({protocol} P2P ✓)")
                };
                st.bedrock_transport = Some(combined);
            }
            st.clone()
        };
        (self.on_update)(snapshot);
    }

    /// Records a live Warden NXS UDP connectivity warning (e.g. `vin1`/`lim1` check failed -> `Door`),
    /// unless connectivity is already verified by Warden or backed by explicit advertised endpoints.
    pub async fn set_bedrock_nat_warning(&self, warning: Option<String>) {
        let snapshot = {
            let mut st = self.status.write().await;
            match warning {
                Some(msg) => {
                    if st.bedrock_advertised_endpoints.is_empty() && !st.bedrock_verified {
                        st.bedrock_nat_warning = Some(msg);
                    }
                }
                None => {
                    st.bedrock_nat_warning = None;
                }
            }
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
                st.bedrock_verified = true;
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

    /// Ensures the Java transport matches the current network topology:
    /// - Direct Public IPv4 (0 Relay) -> stop QUIClime so zero uplink bandwidth is wasted.
    /// - CGNAT / Unmapped -> start QUIClime if currently idle, or force immediate socket rebind
    ///   when Wi-Fi/router IP changed.
    async fn sync_java_transport(&self, has_direct_v4: bool, force_reconnect: bool) {
        if self.stopped.load(Ordering::SeqCst) {
            return;
        }
        let mut guard = self.quiclime.lock().await;
        if has_direct_v4 {
            if !guard.is_stopped() {
                guard.stop().await;
                *guard = QuiclimeHandle::idle();
            }
        } else if guard.is_stopped() {
            *guard = spawn_quiclime_wired(
                self.http.clone(),
                self.java_port,
                Arc::clone(&self.status),
                Arc::clone(&self.on_update),
            );
        } else if force_reconnect {
            guard.trigger_reconnect();
        }
    }

    /// Refreshes NAT/UPnP discovery state into the live `TunnelStatus` snapshot and dynamically
    /// reconciles 0-Relay Direct Public IPv4 vs BBR QUIClime transport.
    pub async fn apply_nat_report(&self, report: &DirectNetworkReport, advertised: Vec<String>) {
        self.apply_nat_report_inner(report, advertised, false).await;
    }

    async fn apply_nat_report_inner(
        &self,
        report: &DirectNetworkReport,
        advertised: Vec<String>,
        wifi_changed: bool,
    ) {
        let public_ipv4 = report.stun_public_ip.or(report.router_wan_ip);
        let direct_usable_ipv4 = if report.java_tcp_mapped && !report.is_cgnat {
            public_ipv4
        } else {
            None
        };
        let webrtc_port = self.bedrock_port.map(compute_webrtc_port);
        let fw_warn = webrtc_port.and_then(detect_local_firewall_warning);
        let nat_warn = webrtc_port.and_then(|wp| build_bedrock_nat_warning(report, wp, &advertised));
        let fresh_lan = report
            .local_lan_ip
            .or_else(|| detect_local_ipv4().ok())
            .map(|ip| ip.to_string());

        let snapshot = {
            let mut guard = self.status.write().await;
            guard.lan_ip = fresh_lan;
            guard.public_ip = public_ipv4.map(|ip| ip.to_string());
            guard.nat_type = Some(report.nat_topology.display_label().to_string());
            guard.upnp_mapped =
                report.java_tcp_mapped || report.bedrock_udp_mapped || report.webrtc_udp_mapped;
            guard.bedrock_webrtc_port = webrtc_port;
            guard.firewall_warning = fw_warn;
            if wifi_changed {
                // Re-verify Bedrock reachability on the new Wi-Fi/IP cleanly
                guard.bedrock_verified = !advertised.is_empty();
            }
            if !advertised.is_empty() {
                guard.bedrock_advertised_endpoints = advertised;
                guard.bedrock_verified = true;
                guard.bedrock_nat_warning = None;
            } else {
                guard.bedrock_advertised_endpoints.clear();
                if !guard.bedrock_verified {
                    guard.bedrock_nat_warning = nat_warn;
                } else {
                    guard.bedrock_nat_warning = None;
                }
            }

            guard.direct_ipv6_endpoint = report
                .global_ipv6
                .map(|ipv6| format!("[{ipv6}]:{}", self.java_port));

            if let Some(ip) = direct_usable_ipv4 {
                let direct_ep = format!("{ip}:{}", self.java_port);
                guard.direct_java_endpoint = Some(direct_ep.clone());
                // Verified 0-Relay Direct Public IPv4 ALWAYS takes priority over overseas QUIC relays
                // to guarantee lowest possible latency and zero double-hop lag!
                guard.java_endpoint = Some(direct_ep);
                guard.active = true;
                guard.latency_ms = Some(0);
                if let Some(mapper) = &report.mapper_used {
                    guard.relay_region = Some(format!("Direct IPv4 · {mapper} (0 Relay)"));
                    guard.message = format!(
                        "AetherNet Direct Public IPv4 aktif via {mapper} (0 Relay — latensi minimum)"
                    );
                }
            } else if guard.direct_java_endpoint.is_some() {
                // Router rotated from Direct Public IPv4 to CGNAT: clear stale direct IP so QUIC takes over
                let old_direct = guard.direct_java_endpoint.take();
                if guard.java_endpoint == old_direct {
                    guard.java_endpoint = None;
                    guard.relay_region = None;
                    guard.latency_ms = None;
                    guard.message =
                        "IP Wi-Fi berubah — menyambung otomatis ke AetherNet QUIC tercepat..."
                            .to_string();
                }
            }

            if let (Some(ip), Some(bport)) = (public_ipv4, self.bedrock_port) {
                if !report.is_cgnat && (report.bedrock_udp_mapped || report.webrtc_udp_mapped) {
                    guard.direct_bedrock_host = Some(ip.to_string());
                    guard.direct_bedrock_port = Some(bport);
                    if guard.bedrock_host.is_none() {
                        guard.bedrock_host = Some(ip.to_string());
                        guard.bedrock_port = Some(bport);
                        guard.bedrock_transport =
                            Some("Direct IPv4 UDP + WebRTC (0 Relay)".to_string());
                    }
                } else {
                    guard.direct_bedrock_host = None;
                    guard.direct_bedrock_port = None;
                }
            }

            guard.clone()
        };

        self.sync_java_transport(direct_usable_ipv4.is_some(), wifi_changed)
            .await;
        (self.on_update)(snapshot);
    }

    pub async fn stop(&self) {
        self.stopped.store(true, Ordering::SeqCst);
        let _ = self.stop_tx.send(true);
        {
            let q = self.quiclime.lock().await;
            q.stop().await;
        }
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

/// Starts the zero-website autonomous public networking stack for a Minecraft server:
/// 1. Uses verified 0-Relay Direct Public IPv4 when non-CGNAT UPnP/NAT-PMP succeeds, otherwise
///    launches the embedded Cubic anti-bufferbloat QUIClime edge automatically.
/// 2. Continuously watches OS routing table (every 4s, zero packets) + periodic 60s STUN public IPv4
///    check + 20m UPnP/NAT-PMP lease renewal so turning Wi-Fi off/on, switching Wi-Fi, or ISP IP
///    rotation automatically re-maps router ports, rebinds QUIC/Direct transport, and notifies the
///    app layer (`on_network_changed`) to re-sync Geyser live without restarting the server.
#[allow(clippy::too_many_arguments)]
pub fn start_autonomous_network<F, N>(
    server_id: String,
    http: HttpClient,
    local_java_port: u16,
    local_bedrock_port: Option<u16>,
    preflight_nat: Option<DirectNetworkReport>,
    initial_advertised: Vec<String>,
    on_update: F,
    on_network_changed: N,
) -> Arc<AutonomousNetworkHandle>
where
    F: Fn(TunnelStatus) + Send + Sync + 'static,
    N: Fn(DirectNetworkReport, String) + Send + Sync + 'static,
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
    let initial_lan_ip = preflight_nat
        .as_ref()
        .and_then(|r| r.local_lan_ip)
        .or_else(|| detect_local_ipv4().ok())
        .map(|ip| ip.to_string());

    let initial = TunnelStatus {
        server_id: server_id.clone(),
        mode: NetworkMode::AetherDirect,
        active: preflight_direct_v4.is_some(),
        claim_url: None,
        java_endpoint: preflight_direct_v4.clone(),
        bedrock_host: None,
        bedrock_port: local_bedrock_port,
        latency_ms: if preflight_direct_v4.is_some() {
            Some(0)
        } else {
            None
        },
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
                "Mengaktifkan AetherNet Mandiri (QUIC Edge tercepat)...".to_string()
            }
        } else {
            "Mengaktifkan AetherNet Mandiri (UPnP/STUN + QUIC Edge tercepat)...".to_string()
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
        lan_ip: initial_lan_ip,
        bedrock_verified: !initial_advertised.is_empty(),
    };

    let status = Arc::new(RwLock::new(initial.clone()));
    let cb: Arc<dyn Fn(TunnelStatus) + Send + Sync> = Arc::new(on_update);
    let on_net_change: Arc<dyn Fn(DirectNetworkReport, String) + Send + Sync> =
        Arc::new(on_network_changed);
    let (stop_tx, stop_rx) = watch::channel(false);
    let stopped = Arc::new(AtomicBool::new(false));
    cb(initial);

    // 1. Start embedded pure-Rust Cubic anti-bufferbloat QUIClime edge ONLY when 0-Relay Direct
    // Public IPv4 is not already confirmed — never overwrite verified Direct Public IPv4!
    let initial_quiclime = if preflight_direct_v4.is_some() {
        QuiclimeHandle::idle()
    } else {
        spawn_quiclime_wired(
            http.clone(),
            local_java_port,
            Arc::clone(&status),
            Arc::clone(&cb),
        )
    };

    let handle = Arc::new(AutonomousNetworkHandle {
        status,
        http,
        quiclime: Arc::new(Mutex::new(initial_quiclime)),
        stop_tx,
        stopped: Arc::clone(&stopped),
        java_port: local_java_port,
        bedrock_port: local_bedrock_port,
        on_update: cb,
    });

    // 2. Hydrate pre-flight NAT report + continuous automatic Wi-Fi/router IP change watcher
    let handle_nat = Arc::clone(&handle);
    let mut rx_nat = stop_rx;
    tokio::spawn(async move {
        let initial_report = match preflight_nat {
            Some(pre) => pre,
            None => discover_and_map_direct(local_java_port, local_bedrock_port).await,
        };
        if stopped.load(Ordering::SeqCst) || *rx_nat.borrow() {
            return;
        }

        handle_nat
            .apply_nat_report(&initial_report, initial_advertised)
            .await;

        let mut last_fp = NetworkFingerprint::capture();
        let mut last_public_v4 = initial_report
            .stun_public_ip
            .or(initial_report.router_wan_ip);
        let mut was_offline = !last_fp.is_online();
        let mut ticks_since_pub_check: u32 = 0;
        let mut ticks_since_upnp_renew: u32 = 0;

        // Poll OS routing table every 4s (0 network packets, <0.05ms CPU) to detect Wi-Fi off/on,
        // SSID switch, DHCP LAN IP change, or ISP IPv6 prefix rotation immediately!
        let mut watch_interval = tokio::time::interval(Duration::from_secs(4));
        watch_interval.tick().await;

        loop {
            tokio::select! {
                _ = watch_interval.tick() => {
                    if stopped.load(Ordering::SeqCst) || *rx_nat.borrow() {
                        break;
                    }

                    let now_fp = NetworkFingerprint::capture();
                    if !now_fp.is_online() {
                        if !was_offline {
                            was_offline = true;
                            let snapshot = {
                                let mut guard = handle_nat.status.write().await;
                                guard.lan_ip = None;
                                guard.message = "Wi-Fi terputus — menunggu jaringan tersambung kembali (Auto-Sync aktif)...".to_string();
                                guard.clone()
                            };
                            (handle_nat.on_update)(snapshot);
                        }
                        continue;
                    }

                    let local_changed = was_offline || now_fp != last_fp;
                    if local_changed {
                        let reason = if was_offline {
                            format!("Wi-Fi tersambung kembali ({})", now_fp.describe())
                        } else {
                            format!("Konfigurasi Wi-Fi/IP berubah ({})", now_fp.describe())
                        };
                        was_offline = false;

                        // Wait 1.5s so router DHCP, IPv6 SLAAC, and DNS finish settling cleanly
                        tokio::select! {
                            _ = tokio::time::sleep(Duration::from_millis(1500)) => {}
                            _ = rx_nat.changed() => {
                                if *rx_nat.borrow() {
                                    break;
                                }
                            }
                        }
                        if stopped.load(Ordering::SeqCst) || *rx_nat.borrow() {
                            break;
                        }

                        last_fp = NetworkFingerprint::capture();
                        let fresh = discover_and_map_direct(local_java_port, local_bedrock_port).await;
                        if stopped.load(Ordering::SeqCst) || *rx_nat.borrow() {
                            break;
                        }
                        last_public_v4 = fresh.stun_public_ip.or(fresh.router_wan_ip);
                        ticks_since_pub_check = 0;
                        ticks_since_upnp_renew = 0;

                        handle_nat
                            .apply_nat_report_inner(&fresh, Vec::new(), true)
                            .await;
                        (on_net_change)(fresh, reason);
                        continue;
                    }

                    ticks_since_pub_check = ticks_since_pub_check.saturating_add(1);
                    ticks_since_upnp_renew = ticks_since_upnp_renew.saturating_add(1);

                    // Every 60s (15 x 4s): lightweight 20-byte STUN probe catches router PPPoE
                    // Public IPv4 rotation even when the laptop never dropped off Wi-Fi!
                    if ticks_since_pub_check >= 15 {
                        ticks_since_pub_check = 0;
                        if let Some(current_pub) = probe_quick_public_ipv4().await {
                            if last_public_v4 != Some(current_pub) {
                                let prev_str = last_public_v4
                                    .map(|ip| ip.to_string())
                                    .unwrap_or_else(|| "belum ada".into());
                                let reason = format!(
                                    "IP Publik Wi-Fi/Router berubah ({prev_str} -> {current_pub})"
                                );
                                let fresh = discover_and_map_direct(local_java_port, local_bedrock_port).await;
                                if stopped.load(Ordering::SeqCst) || *rx_nat.borrow() {
                                    break;
                                }
                                last_fp = NetworkFingerprint::capture();
                                last_public_v4 = fresh.stun_public_ip.or(fresh.router_wan_ip).or(Some(current_pub));
                                ticks_since_upnp_renew = 0;

                                handle_nat
                                    .apply_nat_report_inner(&fresh, Vec::new(), true)
                                    .await;
                                (on_net_change)(fresh, reason);
                                continue;
                            }
                        }
                    }

                    // Every 20 minutes (300 x 4s): silently renew UPnP / NAT-PMP leases for 24/7 uptime
                    if ticks_since_upnp_renew >= 300 {
                        ticks_since_upnp_renew = 0;
                        if map_upnp_ports(local_java_port, local_bedrock_port).await.is_err() {
                            let _ = map_nat_pmp_ports(local_java_port, local_bedrock_port).await;
                        }
                    }
                }
                _ = rx_nat.changed() => {
                    if *rx_nat.borrow() {
                        break;
                    }
                }
            }
        }
    });

    handle
}

