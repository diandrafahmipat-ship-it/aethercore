# Package: `src-tauri/src/infrastructure/networking`

## 1. Purpose
Delivers zero-client-VPN public connectivity via a managed Playit.gg tunnel agent (TCP + UDP behind CGNAT), automatic UPnP IGD port mapping, and local TCP/UDP port & RTT latency diagnostics.

## 2. Public Interface / Exports
- `playit::{PlayitHandle, playit_binary_path, ensure_playit_binary, start_playit_agent}` — Downloads OS/arch-matched Playit.gg binary from GitHub Releases, runs agent tied to server lifecycle, parses first-time claim URLs and live TCP/UDP endpoints.
- `upnp::{UpnpLeaseResult, map_upnp_ports, unmap_upnp_ports}` — Maps/unmaps Java TCP and Bedrock UDP ports on UPnP IGD routers and retrieves public external IP.
- `port_check::{PortCheckReport, check_ports_and_latency, probe_tcp_latency_ms}` — Checks local TCP/UDP port availability and measures TCP handshake latency (ms).

## 3. Dependencies & Data Flow
- Uses `tokio::process`, `igd-next` (`aio_tokio`), `regex`, and `providers::http::HttpClient`.
- Invoked by `application::app_service` on server start/stop and manual tunnel controls; emits `TunnelStatus` updates to the UI.

## 4. Key Invariants & Edge Cases
- Playit.gg secret files live per-server at `<server_dir>/.aethercore/playit.toml` so multiple servers do not collide.
- On Unix, `ensure_playit_binary` sets `0o755` executable permissions after download.
- `PlayitHandle::stop` kills the agent cleanly and flips `active = false`.

## 5. File Map
- `mod.rs` — Exports networking submodules.
- `playit.rs` — Playit.gg binary auto-downloader, process supervisor, and claim/endpoint parser.
- `upnp.rs` — Async UPnP IGD gateway discovery and TCP+UDP port lease manager.
- `port_check.rs` — Local port bindability test and TCP round-trip latency probe.
