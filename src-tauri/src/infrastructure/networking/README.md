# Package: `src-tauri/src/infrastructure/networking`

## 1. Purpose
Delivers **100% autonomous, zero-website, ultra-low-latency global connectivity** (`AetherNet Mandiri`) for Java/TLauncher/Rust TCP and Bedrock UDP/WebRTC clients, alongside Direct UPnP/NAT-PMP/IPv6, Custom Relay, and optional legacy Playit.gg support.

## 2. Public Interface / Exports
- `autonomous::{AutonomousNetworkHandle, start_autonomous_network}` — Default `NetworkMode::AetherDirect` orchestrator accepting pre-flight `DirectNetworkReport` (mapped before JVM boot), managing 25-minute UPnP/NAT-PMP lease renewal, embedded pure-Rust QUIClime edge tunneling, live Geyser NetherNet P2P endpoint publication (`*.wdn.gg:443`), live Warden NXS NAT warnings, and Bedrock advertised endpoints.
- `quiclime::{QuiclimeHandle, EdgeCandidate, QuiclimeUpdate, benchmark_fastest_edges, start_quiclime_tunnel, encode_varint, encode_control_frame, decode_control_payload}` — Embedded native `quinn` QUIC client that benchmarks global regional PoPs (`sg`, `ap`, `jp`, `eu`, `na` + broker) in parallel, picks the strictly lowest-latency node, forwards incoming player streams to `127.0.0.1:<java_port>` with `TCP_NODELAY`, and auto-recovers 24/7 with zero website/login.
- `nat::{NatTopology, StunObservation, NatPmpLeaseResult, DirectNetworkReport, probe_stun_nat, map_nat_pmp_ports, unmap_nat_pmp_ports, discover_and_map_direct, build_geyser_advertise_addresses, normalize_endpoint_string, resolve_advertise_endpoint, detect_local_firewall_warning, build_bedrock_nat_warning, is_private_or_cgnat_ipv4, is_global_unicast_ipv6, detect_global_ipv6, build_stun_binding_request, parse_stun_binding_response, build_nat_pmp_map_request, parse_nat_pmp_map_response}` — Pure-Rust RFC 5389 STUN, RFC 6886 NAT-PMP, Global IPv6 discovery, CGNAT/Direct NAT classifier, Geyser `advertise-addresses` policy builder, and non-privileged Linux UFW detector.
- `upnp::{UpnpLeaseResult, compute_webrtc_port, detect_local_ipv4, map_upnp_ports, unmap_upnp_ports}` — Async UPnP IGD gateway mapper (binding SSDP to the active LAN IPv4 interface first with wildcard fallback) covering Java TCP, Bedrock RakNet UDP, Bedrock NetherNet signaling TCP, and Bedrock WebRTC UDP (`bedrock_port + 100`).
- `port_check::{PortCheckReport, SuggestedPorts, detect_lan_ipv4, is_tcp_port_free, is_udp_port_free, find_free_tcp_port, find_free_udp_port, suggest_conflict_free_ports, check_ports_and_latency, probe_tcp_latency_ms}` — Live OS bindability checks, conflict-free port allocator, LAN IPv4 discovery, and TCP RTT probes.
- `playit::{PlayitHandle, BedrockUdpBoosterUpdate, playit_binary_path, ensure_playit_binary, start_playit_agent, start_playit_bedrock_udp_booster, extract_playit_lifecycle, extract_webrtc_udp_endpoint_from_lifecycle}` — Playit.gg v2 daemon supervisor (`--ipc stdio`) supporting both full legacy tunnels and lightweight UDP-only **Hybrid Bedrock CGNAT Booster** sidecars forwarding to Geyser `webrtc-port`.

## 3. Dependencies & Data Flow
- Uses `quinn`, `rustls` (`ring` + `webpki-roots`), `igd-next`, `tokio::net`, `rand`, `serde_json`, and `providers::http::HttpClient`.
- Invoked by `application::app_service` pre-flight BEFORE Geyser config sync & JVM boot, on live mode switching, and on-demand via `probe_server_nat`; receives live Geyser NetherNet NXS hostnames & reachability warnings from `process::runner::RunnerObserver`.

## 4. Key Invariants & Edge Cases
- Zero `.unwrap()` / `.expect()` across all network packet parsers (STUN, NAT-PMP, QUIClime control frames).
- **0-Relay Direct Priority:** When `discover_and_map_direct` verifies non-CGNAT `DirectPublic` IPv4 via UPnP/NAT-PMP, `start_autonomous_network` keeps `<public_ip>:<java_port>` as primary `java_endpoint` and never lets an overseas QUIC relay overwrite it (`QuiclimeHandle::idle()`).
- **Pre-Flight Before JVM Boot:** `discover_and_map_direct` runs synchronously (5s cap) before `Geyser/config.yml` is written so UPnP/NAT-PMP maps WebRTC UDP (`19232`) before Geyser binds it, and `advertise-addresses` is only written when backed by a non-CGNAT mapped IP or explicit UDP relay (never breaking STUN fallback behind CGNAT).
- **Zero-Bufferbloat QUIClime (CGNAT Fallback):** Uses RFC 8312 **Cubic** congestion control (`quinn::congestion::CubicConfig`) with RFC 9002 `initial_window(14_720)` (avoiding `quinn-proto 0.11.19`'s experimental BBR unbounded-cwnd bug), fragmentation-free `initial_mtu(1280)` + `mtu_discovery_config(None)` safe on PPPoE/CGNAT/4G-5G, balanced low-bufferbloat flow-control windows (`512 KiB` stream / `512 KiB` send / `2 MiB` receive), `TCP_NODELAY = true`, direct 16 KiB bidirectional forwarding, 5s QUIC keepalive, median-of-3 RTT PoP selection, and automatic exponential backoff reconnect.
- UPnP and NAT-PMP leases renew every 25 minutes automatically and unmap cleanly on `stop()`.

## 5. File Map
- `mod.rs` — Exports networking submodules.
- `autonomous.rs` — Unified `AetherNet Mandiri` zero-website network orchestrator.
- `quiclime.rs` — Pure-Rust embedded QUIClime client & parallel lowest-RTT edge selector.
- `nat.rs` — Pure-Rust RFC 5389 STUN, RFC 6886 NAT-PMP, Global IPv6, and CGNAT detector.
- `upnp.rs` — Async UPnP IGD gateway mapper for Java TCP + Bedrock RakNet/NetherNet/WebRTC.
- `port_check.rs` — Live OS port bindability checks, conflict-free allocator, LAN IP discovery, and RTT probe.
- `playit.rs` — Optional legacy Playit.gg v2 daemon downloader and `--ipc stdio` supervisor.
