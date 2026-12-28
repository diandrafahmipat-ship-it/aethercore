# Package: `src-tauri/src/infrastructure/networking`

## 1. Purpose
Delivers **100% autonomous, zero-website, ultra-low-latency global connectivity** (`AetherNet Mandiri`) for Java/TLauncher/Rust TCP and Bedrock UDP/WebRTC clients, alongside Direct UPnP/NAT-PMP/IPv6, Custom Relay, and optional legacy Playit.gg support.

## 2. Public Interface / Exports
- `autonomous::{AutonomousNetworkHandle, start_autonomous_network}` — Default `NetworkMode::AetherDirect` orchestrator combining UPnP IGD/NAT-PMP + 25-minute lease renewal, STUN/IPv6/CGNAT discovery, embedded pure-Rust QUIClime edge tunneling, and live Geyser NetherNet P2P endpoint publication (`*.wdn.gg:443`).
- `quiclime::{QuiclimeHandle, EdgeCandidate, QuiclimeUpdate, benchmark_fastest_edges, start_quiclime_tunnel, encode_varint, encode_control_frame, decode_control_payload}` — Embedded native `quinn` QUIC client that benchmarks global regional PoPs (`sg`, `ap`, `jp`, `eu`, `na` + broker) in parallel, picks the strictly lowest-latency node, forwards incoming player streams to `127.0.0.1:<java_port>` with `TCP_NODELAY`, and auto-recovers 24/7 with zero website/login.
- `nat::{NatTopology, StunObservation, NatPmpLeaseResult, DirectNetworkReport, probe_stun_nat, map_nat_pmp_ports, unmap_nat_pmp_ports, discover_and_map_direct, is_private_or_cgnat_ipv4, is_global_unicast_ipv6, detect_global_ipv6, build_stun_binding_request, parse_stun_binding_response, build_nat_pmp_map_request, parse_nat_pmp_map_response}` — Pure-Rust RFC 5389 STUN, RFC 6886 NAT-PMP, Global IPv6 discovery, and CGNAT/Direct NAT classifier.
- `upnp::{UpnpLeaseResult, compute_webrtc_port, detect_local_ipv4, map_upnp_ports, unmap_upnp_ports}` — Async UPnP IGD gateway mapper covering Java TCP, Bedrock RakNet UDP, Bedrock NetherNet signaling TCP, and Bedrock WebRTC UDP (`bedrock_port + 100`).
- `port_check::{PortCheckReport, SuggestedPorts, detect_lan_ipv4, is_tcp_port_free, is_udp_port_free, find_free_tcp_port, find_free_udp_port, suggest_conflict_free_ports, check_ports_and_latency, probe_tcp_latency_ms}` — Live OS bindability checks, conflict-free port allocator, LAN IPv4 discovery, and TCP RTT probes.
- `playit::{PlayitHandle, playit_binary_path, ensure_playit_binary, start_playit_agent, extract_playit_lifecycle}` — Optional legacy Playit.gg v2 daemon supervisor (`--ipc stdio`).

## 3. Dependencies & Data Flow
- Uses `quinn`, `rustls` (`ring` + `webpki-roots`), `igd-next`, `tokio::net`, `rand`, `serde_json`, and `providers::http::HttpClient`.
- Invoked by `application::app_service` on server startup, live mode switching, and port diagnostics; receives live Geyser NetherNet NXS hostnames from `process::runner::RunnerObserver::on_nethernet_endpoint`.

## 4. Key Invariants & Edge Cases
- Zero `.unwrap()` / `.expect()` across all network packet parsers (STUN, NAT-PMP, QUIClime control frames).
- `quiclime` uses `TCP_NODELAY = true` on local sockets, 5s QUIC keepalive, 4 MiB/16 MiB flow-control windows, and automatic exponential backoff reconnect so home Wi-Fi blips never stall the tunnel.
- UPnP and NAT-PMP leases renew every 25 minutes automatically and unmap cleanly on `stop()`.

## 5. File Map
- `mod.rs` — Exports networking submodules.
- `autonomous.rs` — Unified `AetherNet Mandiri` zero-website network orchestrator.
- `quiclime.rs` — Pure-Rust embedded QUIClime client & parallel lowest-RTT edge selector.
- `nat.rs` — Pure-Rust RFC 5389 STUN, RFC 6886 NAT-PMP, Global IPv6, and CGNAT detector.
- `upnp.rs` — Async UPnP IGD gateway mapper for Java TCP + Bedrock RakNet/NetherNet/WebRTC.
- `port_check.rs` — Live OS port bindability checks, conflict-free allocator, LAN IP discovery, and RTT probe.
- `playit.rs` — Optional legacy Playit.gg v2 daemon downloader and `--ipc stdio` supervisor.
