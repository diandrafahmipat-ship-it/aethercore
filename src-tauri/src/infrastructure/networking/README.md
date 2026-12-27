# Package: `src-tauri/src/infrastructure/networking`

## 1. Purpose
Delivers zero-client-VPN public connectivity via a managed Playit.gg tunnel agent (TCP + UDP behind CGNAT), automatic UPnP IGD port mapping, and local TCP/UDP port & RTT latency diagnostics.

## 2. Public Interface / Exports
- `playit::{PlayitHandle, playit_binary_path, ensure_playit_binary, start_playit_agent, extract_playit_lifecycle}` — Downloads OS/arch-matched Playit.gg v2 daemon (`playitd`), runs it over `--secret-path <file> --ipc stdio`, executes Playit Claim HTTP API (`/claim/setup` + `/claim/exchange`), and parses live structured tunnel JSON endpoints.
- `upnp::{UpnpLeaseResult, map_upnp_ports, unmap_upnp_ports}` — Maps/unmaps Java TCP and Bedrock UDP ports on UPnP IGD routers and retrieves public external IP.
- `port_check::{PortCheckReport, SuggestedPorts, detect_lan_ipv4, is_tcp_port_free, is_udp_port_free, find_free_tcp_port, find_free_udp_port, suggest_conflict_free_ports, check_ports_and_latency, probe_tcp_latency_ms}` — Performs live OS TCP/UDP bind checks, conflict-free port allocation, LAN IPv4 discovery, and TCP RTT latency probes.

## 3. Dependencies & Data Flow
- Uses `tokio::process`, `igd-next` (`aio_tokio`), `serde_json`, `uuid`, and `providers::http::HttpClient`.
- Invoked by `application::app_service` on server creation, pre-flight server start port guard, tunnel start/stop, and manual port diagnostics.

## 4. Key Invariants & Edge Cases
- Playit.gg secret files live per-server at `<server_dir>/.aethercore/playit.toml` and use `--ipc stdio` (avoiding Unix `sun_path` 108-byte socket limits and tying daemon lifetime to parent stdin).
- On Unix, `ensure_playit_binary` sets `0o755` executable permissions after download (and extracts `playitd` from macOS `.tar.gz`).
- `is_tcp_port_free` / `is_udp_port_free` test both `0.0.0.0` and `127.0.0.1` binds sequentially to detect external Minecraft servers before JVM launch.

## 5. File Map
- `mod.rs` — Exports networking submodules.
- `playit.rs` — Playit.gg v2 daemon downloader, `--ipc stdio` JSON supervisor, and Claim API flow.
- `upnp.rs` — Async UPnP IGD gateway discovery and TCP+UDP port lease manager.
- `port_check.rs` — Live OS port bindability checks, conflict-free allocator, LAN IP discovery, and RTT probe.
