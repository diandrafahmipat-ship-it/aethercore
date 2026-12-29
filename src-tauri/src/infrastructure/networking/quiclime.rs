use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use quinn::{ClientConfig, Endpoint, IdleTimeout, TransportConfig, VarInt};
use serde::{Deserialize, Serialize};
use tokio::io::AsyncWriteExt;
use tokio::net::TcpStream;
use tokio::sync::{watch, RwLock};

use crate::domain::error::{DomainError, DomainResult};
use crate::infrastructure::providers::http::HttpClient;

const BROKER_URL: &str = "https://broker.e4mc.link/getBestRelay";
const QUICLIME_ALPN: &[u8] = b"quiclime";
const DEFAULT_QUIC_PORT: u16 = 25575;
const MC_PING_PORT: u16 = 25565;

#[derive(Debug, Clone)]
pub struct EdgeCandidate {
    pub id: String,
    pub label: String,
    pub host: String,
    pub quic_port: u16,
    pub probed_rtt_ms: Option<u32>,
}

const KNOWN_EDGES: &[(&str, &str, &str)] = &[
    ("sg", "Singapore", "sg.e4mc.link"),
    ("ap", "Asia-Pacific", "ap.e4mc.link"),
    ("jp", "Tokyo", "jp.e4mc.link"),
    ("eu", "Europe", "eu.e4mc.link"),
    ("na", "North America", "na.e4mc.link"),
];

#[derive(Debug, Deserialize)]
struct BrokerRelayResponse {
    id: String,
    host: String,
    port: u16,
}

#[derive(Debug, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum QuiclimeServerbound {
    RequestDomainAssignment,
}

#[derive(Debug, Deserialize, PartialEq, Eq)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum QuiclimeClientbound {
    UnknownMessage,
    HasCapabilities { caps: Vec<String> },
    DomainAssignmentComplete { domain: String },
    RequestMessageBroadcast { message: String },
    TicketRegistered,
}

#[derive(Debug, Clone)]
pub struct QuiclimeUpdate {
    pub active: bool,
    pub domain: Option<String>,
    pub edge_label: Option<String>,
    pub rtt_ms: Option<u32>,
    pub message: String,
}

/// Encodes an unsigned 32-bit integer using Minecraft/QUIClime VarInt framing.
pub fn encode_varint(mut value: u32) -> Vec<u8> {
    let mut out = Vec::with_capacity(5);
    loop {
        let mut byte = (value & 0x7F) as u8;
        value >>= 7;
        if value != 0 {
            byte |= 0x80;
        }
        out.push(byte);
        if value == 0 {
            break;
        }
    }
    out
}

/// Frames a serverbound QUIClime control message as `[VarInt(len)][UTF-8 JSON]`.
pub fn encode_control_frame(msg: &QuiclimeServerbound) -> DomainResult<Vec<u8>> {
    let json = serde_json::to_vec(msg)
        .map_err(|e| DomainError::Network(format!("QUIClime serialize error: {e}")))?;
    let mut frame = encode_varint(json.len() as u32);
    frame.extend_from_slice(&json);
    Ok(frame)
}

/// Parses a clientbound QUIClime control message frame (`[u8 len][UTF-8 JSON]`).
pub fn decode_control_payload(payload: &[u8]) -> DomainResult<QuiclimeClientbound> {
    serde_json::from_slice(payload)
        .map_err(|e| DomainError::Network(format!("QUIClime control parse error: {e}")))
}

fn friendly_region_label(id: &str, host: &str) -> String {
    for (k, label, known_host) in KNOWN_EDGES {
        if id.eq_ignore_ascii_case(k) || host.eq_ignore_ascii_case(known_host) {
            return format!("{label} ({k})");
        }
    }
    format!("{} ({})", id.to_uppercase(), host)
}

async fn probe_edge_tcp_rtt(host: &str, port: u16) -> Option<u32> {
    // Take median of 3 fast probes so cold-start DNS/ARP jitter never picks a congested PoP.
    let mut samples = Vec::with_capacity(3);
    for _ in 0..3 {
        let start = Instant::now();
        let res = tokio::time::timeout(
            Duration::from_millis(1200),
            TcpStream::connect((host, port)),
        )
        .await;
        if let Ok(Ok(stream)) = res {
            let _ = stream.set_nodelay(true);
            samples.push(start.elapsed().as_millis().min(u32::MAX as u128) as u32);
        }
    }
    if samples.is_empty() {
        return None;
    }
    samples.sort_unstable();
    Some(samples[samples.len() / 2])
}

/// Discovers and benchmarks all global QUIClime edges in parallel (plus broker recommendation)
/// and returns candidates strictly ordered from lowest median RTT (ms) to highest.
pub async fn benchmark_fastest_edges(http: &HttpClient) -> Vec<EdgeCandidate> {
    let broker_fut = async {
        tokio::time::timeout(
            Duration::from_secs(3),
            http.get_json::<BrokerRelayResponse>(BROKER_URL),
        )
        .await
        .ok()
        .and_then(Result::ok)
    };

    let mut edge_list: Vec<EdgeCandidate> = KNOWN_EDGES
        .iter()
        .map(|(id, label, host)| EdgeCandidate {
            id: (*id).to_string(),
            label: format!("{label} ({id})"),
            host: (*host).to_string(),
            quic_port: DEFAULT_QUIC_PORT,
            probed_rtt_ms: None,
        })
        .collect();

    if let Some(broker) = broker_fut.await {
        if !edge_list
            .iter()
            .any(|e| e.host.eq_ignore_ascii_case(&broker.host))
        {
            edge_list.push(EdgeCandidate {
                label: friendly_region_label(&broker.id, &broker.host),
                id: broker.id,
                host: broker.host,
                quic_port: broker.port,
                probed_rtt_ms: None,
            });
        } else if let Some(existing) = edge_list
            .iter_mut()
            .find(|e| e.host.eq_ignore_ascii_case(&broker.host))
        {
            existing.quic_port = broker.port;
        }
    }

    let mut handles = Vec::with_capacity(edge_list.len());
    for candidate in edge_list {
        handles.push(tokio::spawn(async move {
            let rtt = probe_edge_tcp_rtt(&candidate.host, MC_PING_PORT).await;
            EdgeCandidate {
                probed_rtt_ms: rtt,
                ..candidate
            }
        }));
    }

    let mut measured = Vec::with_capacity(handles.len());
    for h in handles {
        if let Ok(item) = h.await {
            measured.push(item);
        }
    }

    measured.sort_by_key(|c| c.probed_rtt_ms.unwrap_or(u32::MAX));
    measured
}

fn build_quinn_client_config() -> DomainResult<ClientConfig> {
    let mut roots = rustls::RootCertStore::empty();
    roots.extend(webpki_roots::TLS_SERVER_ROOTS.iter().cloned());

    #[allow(deprecated)]
    let provider = Arc::new(rustls::crypto::ring::default_provider());
    let mut tls_cfg = rustls::ClientConfig::builder_with_provider(provider)
        .with_safe_default_protocol_versions()
        .map_err(|e| DomainError::Network(format!("TLS version config error: {e}")))?
        .with_root_certificates(roots)
        .with_no_client_auth();
    tls_cfg.alpn_protocols = vec![QUICLIME_ALPN.to_vec()];

    let quic_crypto = quinn::crypto::rustls::QuicClientConfig::try_from(tls_cfg)
        .map_err(|e| DomainError::Network(format!("QUIC TLS init error: {e}")))?;
    let mut client_cfg = ClientConfig::new(Arc::new(quic_crypto));

    let mut transport = TransportConfig::default();
    transport.keep_alive_interval(Some(Duration::from_secs(5)));
    if let Ok(idle) = IdleTimeout::try_from(Duration::from_secs(30)) {
        transport.max_idle_timeout(Some(idle));
    }
    // Production RFC 8312 CUBIC with RFC 9002 initial window (14,720 bytes = ~10 packets):
    // Avoids upstream quinn-proto 0.11.19 experimental BBR's STARTUP unbounded-cwnd bug
    // (`cwnd_gain < target_window` + 240 KB initial burst) which flooded residential Wi-Fi/PPPoE uplinks.
    let mut cubic = quinn::congestion::CubicConfig::default();
    cubic.initial_window(14_720);
    transport.congestion_controller_factory(Arc::new(cubic));
    transport.initial_rtt(Duration::from_millis(45));
    // Lock fragmentation-free 1280-byte QUIC MTU (safe on every PPPoE 1492, CGNAT, and 4G/5G NAT64 link)
    transport.initial_mtu(1280);
    transport.mtu_discovery_config(None);
    // Low-bufferbloat flow windows keep interactive combat/movement packets crisp behind chunk streaming.
    transport.stream_receive_window(VarInt::from_u32(512 * 1024));
    transport.receive_window(VarInt::from_u32(2 * 1024 * 1024));
    transport.send_window(512 * 1024);

    client_cfg.transport_config(Arc::new(transport));
    Ok(client_cfg)
}

/// Active handle for an embedded pure-Rust QUIClime zero-website public tunnel.
pub struct QuiclimeHandle {
    stop_tx: watch::Sender<bool>,
    reconnect_tx: watch::Sender<u64>,
    stopped: Arc<AtomicBool>,
    pub latest: Arc<RwLock<QuiclimeUpdate>>,
}

impl QuiclimeHandle {
    /// Returns a no-op stopped handle when 0-Relay Direct Public IPv4 is already confirmed active.
    pub fn idle() -> Arc<Self> {
        let (stop_tx, _stop_rx) = watch::channel(true);
        let (reconnect_tx, _reconnect_rx) = watch::channel(0u64);
        Arc::new(Self {
            stop_tx,
            reconnect_tx,
            stopped: Arc::new(AtomicBool::new(true)),
            latest: Arc::new(RwLock::new(QuiclimeUpdate {
                active: false,
                domain: None,
                edge_label: None,
                rtt_ms: None,
                message: "Direct Public IPv4 aktif (0 Relay — QUIC relay tidak diperlukan)".to_string(),
            })),
        })
    }

    pub fn is_stopped(&self) -> bool {
        self.stopped.load(Ordering::SeqCst)
    }

    /// Forces an immediate socket teardown & fresh edge re-benchmark (e.g. after Wi-Fi off/on
    /// or IP rotation) so the tunnel recovers in ~1–2s without waiting for QUIC idle timeout.
    pub fn trigger_reconnect(&self) {
        if self.stopped.load(Ordering::SeqCst) {
            return;
        }
        let next = self.reconnect_tx.borrow().wrapping_add(1);
        let _ = self.reconnect_tx.send(next);
    }

    pub async fn stop(&self) {
        self.stopped.store(true, Ordering::SeqCst);
        let _ = self.stop_tx.send(true);
        let mut st = self.latest.write().await;
        st.active = false;
        st.message = "AetherNet QUIC tunnel dihentikan".to_string();
    }
}

/// Launches the embedded zero-website QUIClime supervisor for a local Minecraft Java TCP port.
/// Benchmarks the fastest regional PoP automatically, maintains a persistent QUIC session with
/// 5s keepalive, bridges each incoming player stream to `127.0.0.1:<local_java_port>` with
/// `TCP_NODELAY`, and auto-recovers seamlessly if the host network drops or changes Wi-Fi.
pub fn start_quiclime_tunnel<F>(
    http: HttpClient,
    local_java_port: u16,
    on_update: F,
) -> Arc<QuiclimeHandle>
where
    F: Fn(QuiclimeUpdate) + Send + Sync + 'static,
{
    let (stop_tx, stop_rx) = watch::channel(false);
    let (reconnect_tx, reconnect_rx) = watch::channel(0u64);
    let stopped = Arc::new(AtomicBool::new(false));
    let initial = QuiclimeUpdate {
        active: false,
        domain: None,
        edge_label: None,
        rtt_ms: None,
        message: "Mencari node QUIC tercepat (tanpa website/login)...".to_string(),
    };
    let latest = Arc::new(RwLock::new(initial.clone()));
    let cb = Arc::new(on_update);
    cb(initial);

    let stopped_c = Arc::clone(&stopped);
    let latest_c = Arc::clone(&latest);
    let cb_c = Arc::clone(&cb);

    tokio::spawn(async move {
        let mut backoff_secs = 2u64;
        let mut rx = stop_rx;
        let mut rec_rx = reconnect_rx;

        loop {
            if stopped_c.load(Ordering::SeqCst) || *rx.borrow() {
                break;
            }
            // Mark any pending reconnect epoch as seen before starting a fresh benchmark/session
            let _ = *rec_rx.borrow_and_update();

            let edges = benchmark_fastest_edges(&http).await;
            let mut connected_once = false;
            let mut reconnect_requested = false;

            for edge in edges {
                if stopped_c.load(Ordering::SeqCst) || *rx.borrow() {
                    return;
                }
                match run_single_quiclime_session(
                    &edge,
                    local_java_port,
                    &mut rx,
                    &mut rec_rx,
                    &stopped_c,
                    &latest_c,
                    &cb_c,
                )
                .await
                {
                    Ok(SessionExit::ReconnectRequested) => {
                        reconnect_requested = true;
                        backoff_secs = 1;
                        break;
                    }
                    Ok(SessionExit::Ended { was_active }) => {
                        if was_active {
                            connected_once = true;
                            backoff_secs = 2;
                        }
                        if stopped_c.load(Ordering::SeqCst) || *rx.borrow() {
                            return;
                        }
                        break;
                    }
                    Err(err) => {
                        tracing::debug!(
                            "AetherNet QUIC edge {} unavailable: {}",
                            edge.host,
                            err
                        );
                    }
                }
            }

            if stopped_c.load(Ordering::SeqCst) || *rx.borrow() {
                break;
            }

            if reconnect_requested {
                continue;
            }

            let msg = if connected_once {
                format!("Koneksi QUIC terputus sementara — menyambung ulang dalam {backoff_secs}d...")
            } else {
                format!("Mencoba ulang node QUIC terdekat dalam {backoff_secs}d...")
            };
            let upd = QuiclimeUpdate {
                active: false,
                domain: None,
                edge_label: None,
                rtt_ms: None,
                message: msg,
            };
            *latest_c.write().await = upd.clone();
            cb_c(upd);

            tokio::select! {
                _ = tokio::time::sleep(Duration::from_secs(backoff_secs)) => {
                    backoff_secs = (backoff_secs * 2).min(20);
                }
                _ = rec_rx.changed() => {
                    backoff_secs = 1;
                }
                _ = rx.changed() => {
                    if *rx.borrow() {
                        break;
                    }
                }
            }
        }
    });

    Arc::new(QuiclimeHandle {
        stop_tx,
        reconnect_tx,
        stopped,
        latest,
    })
}

enum SessionExit {
    Ended { was_active: bool },
    ReconnectRequested,
}

async fn run_single_quiclime_session<F>(
    edge: &EdgeCandidate,
    local_java_port: u16,
    stop_rx: &mut watch::Receiver<bool>,
    reconnect_rx: &mut watch::Receiver<u64>,
    stopped: &Arc<AtomicBool>,
    latest: &Arc<RwLock<QuiclimeUpdate>>,
    cb: &Arc<F>,
) -> DomainResult<SessionExit>
where
    F: Fn(QuiclimeUpdate) + Send + Sync + 'static,
{
    let client_cfg = build_quinn_client_config()?;
    let mut endpoint = Endpoint::client(SocketAddr::new(IpAddr::V4(Ipv4Addr::UNSPECIFIED), 0))
        .map_err(|e| DomainError::Network(format!("QUIC client socket bind failed: {e}")))?;
    endpoint.set_default_client_config(client_cfg);

    let resolved_addrs: Vec<SocketAddr> =
        tokio::net::lookup_host((edge.host.as_str(), edge.quic_port))
            .await
            .map_err(|e| DomainError::Network(format!("DNS resolve {} failed: {e}", edge.host)))?
            .filter(|a| a.is_ipv4())
            .collect();

    let remote_addr = resolved_addrs
        .into_iter()
        .next()
        .ok_or_else(|| DomainError::Network(format!("No IPv4 address for {}", edge.host)))?;

    let connecting = endpoint
        .connect(remote_addr, &edge.host)
        .map_err(|e| DomainError::Network(format!("QUIC connect setup failed: {e}")))?;

    let conn = tokio::select! {
        res = tokio::time::timeout(Duration::from_secs(6), connecting) => {
            res.map_err(|_| DomainError::Network(format!("QUIC handshake timeout to {}", edge.host)))?
               .map_err(|e| DomainError::Network(format!("QUIC handshake failed: {e}")))?
        }
        _ = reconnect_rx.changed() => {
            endpoint.close(VarInt::from_u32(0), b"wifi-rebind");
            return Ok(SessionExit::ReconnectRequested);
        }
        _ = stop_rx.changed() => {
            endpoint.close(VarInt::from_u32(0), b"stopped");
            return Ok(SessionExit::Ended { was_active: false });
        }
    };

    // Open control bidirectional stream and request domain assignment
    let (mut ctrl_send, mut ctrl_recv) = conn
        .open_bi()
        .await
        .map_err(|e| DomainError::Network(format!("QUIC open control stream failed: {e}")))?;

    let frame = encode_control_frame(&QuiclimeServerbound::RequestDomainAssignment)?;
    ctrl_send
        .write_all(&frame)
        .await
        .map_err(|e| DomainError::Network(format!("QUIC control write failed: {e}")))?;

    let domain = tokio::time::timeout(Duration::from_secs(6), async {
        let mut len_buf = [0u8; 1];
        ctrl_recv
            .read_exact(&mut len_buf)
            .await
            .map_err(|e| DomainError::Network(format!("QUIC control read len failed: {e}")))?;
        let msg_len = len_buf[0] as usize;
        if msg_len == 0 {
            return Err(DomainError::Network("Empty QUIClime control response".into()));
        }
        let mut payload = vec![0u8; msg_len];
        ctrl_recv
            .read_exact(&mut payload)
            .await
            .map_err(|e| DomainError::Network(format!("QUIC control read body failed: {e}")))?;
        match decode_control_payload(&payload)? {
            QuiclimeClientbound::DomainAssignmentComplete { domain } => Ok(domain),
            other => Err(DomainError::Network(format!(
                "Unexpected QUIClime control message: {other:?}"
            ))),
        }
    })
    .await
    .map_err(|_| DomainError::Network("Timed out waiting for domain assignment".into()))??;

    let live_rtt_ms = edge
        .probed_rtt_ms
        .unwrap_or_else(|| conn.rtt().as_millis().min(u32::MAX as u128) as u32);

    let active_upd = QuiclimeUpdate {
        active: true,
        domain: Some(domain.clone()),
        edge_label: Some(edge.label.clone()),
        rtt_ms: Some(live_rtt_ms),
        message: format!(
            "AetherNet Mandiri Online via {} ({} ms) — tanpa website/login",
            edge.label, live_rtt_ms
        ),
    };
    *latest.write().await = active_upd.clone();
    cb(active_upd);

    // Keep control stream alive & drain any broadcast notices cleanly
    let ctrl_drain = tokio::spawn(async move {
        let _keep_send = ctrl_send;
        let mut len_buf = [0u8; 1];
        while ctrl_recv.read_exact(&mut len_buf).await.is_ok() {
            let n = len_buf[0] as usize;
            if n == 0 {
                break;
            }
            let mut discard = vec![0u8; n];
            if ctrl_recv.read_exact(&mut discard).await.is_err() {
                break;
            }
        }
    });

    // Periodic live QUIC RTT refresh every 15s
    let mut rtt_tick = tokio::time::interval(Duration::from_secs(15));
    rtt_tick.tick().await;

    let mut reconnect_triggered = false;
    loop {
        if stopped.load(Ordering::SeqCst) || *stop_rx.borrow() {
            break;
        }
        tokio::select! {
            accept_res = conn.accept_bi() => {
                match accept_res {
                    Ok((quic_send, quic_recv)) => {
                        tokio::spawn(async move {
                            proxy_player_stream(quic_send, quic_recv, local_java_port).await;
                        });
                    }
                    Err(err) => {
                        tracing::debug!("QUIClime stream accept ended: {}", err);
                        break;
                    }
                }
            }
            _ = rtt_tick.tick() => {
                let rtt = conn.rtt().as_millis().min(u32::MAX as u128) as u32;
                let upd = QuiclimeUpdate {
                    active: true,
                    domain: Some(domain.clone()),
                    edge_label: Some(edge.label.clone()),
                    rtt_ms: Some(rtt),
                    message: format!(
                        "AetherNet Mandiri Online via {} ({} ms) — tanpa website/login",
                        edge.label, rtt
                    ),
                };
                *latest.write().await = upd.clone();
                cb(upd);
            }
            _ = reconnect_rx.changed() => {
                reconnect_triggered = true;
                break;
            }
            _ = stop_rx.changed() => {
                if *stop_rx.borrow() {
                    break;
                }
            }
        }
    }

    ctrl_drain.abort();
    conn.close(
        VarInt::from_u32(0),
        if reconnect_triggered {
            b"aethercore-wifi-rebind"
        } else {
            b"aethercore-shutdown"
        },
    );
    endpoint.close(VarInt::from_u32(0), b"aethercore-shutdown");
    if reconnect_triggered {
        Ok(SessionExit::ReconnectRequested)
    } else {
        Ok(SessionExit::Ended { was_active: true })
    }
}

/// Proxies one incoming remote Minecraft player QUIC stream to `127.0.0.1:<local_java_port>`
/// with `TCP_NODELAY = true` and 16 KiB zero-overhead direct read/write loops.
async fn proxy_player_stream(
    mut quic_send: quinn::SendStream,
    mut quic_recv: quinn::RecvStream,
    local_java_port: u16,
) {
    use tokio::io::AsyncReadExt;

    let Ok(tcp) = TcpStream::connect((Ipv4Addr::LOCALHOST, local_java_port)).await else {
        let _ = quic_send.finish();
        return;
    };
    let _ = tcp.set_nodelay(true);
    let (mut tcp_read, mut tcp_write) = tcp.into_split();

    let c2s = async {
        let mut buf = [0u8; 16384];
        while let Ok(Some(n)) = quic_recv.read(&mut buf).await {
            if n == 0 || tcp_write.write_all(&buf[..n]).await.is_err() {
                break;
            }
        }
        let _ = tcp_write.shutdown().await;
    };
    let s2c = async {
        let mut buf = [0u8; 16384];
        while let Ok(n) = tcp_read.read(&mut buf).await {
            if n == 0 || quic_send.write_all(&buf[..n]).await.is_err() {
                break;
            }
        }
        let _ = quic_send.finish();
    };

    tokio::join!(c2s, s2c);
}
