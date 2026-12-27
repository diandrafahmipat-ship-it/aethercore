# Package: `src-tauri/src/infrastructure/providers`

## 1. Purpose
Provides resilient async HTTP streaming downloads (with atomic `.part` writes and SHA256 validation) and upstream API clients for Minecraft server engines, Modrinth, and PaperMC Hangar.

## 2. Public Interface / Exports
- `http::{HttpClient, split_byte_ranges}` — Shared `reqwest` rustls client with `get_json`, `download_file`, and `download_file_with_speed` (auto-accelerated **6-stream parallel HTTP/1.1 Range downloads** for files >= 4 MiB with per-chunk disk resume, sliding-window speed telemetry, 120ms IPC throttle, and streaming SHA256 verification).
- `engines::{ResolvedEngineArtifact, fetch_engine_versions, resolve_engine_artifact, download_engine_artifact}` — Dynamic version & artifact resolver (PaperMC Fill v3, Purpur v2, Fabric Meta, Mojang Piston, Forge, NeoForge, MCJars) with local verified cache reuse.
- `modrinth::{search_modrinth, list_modrinth_versions, resolve_modrinth_version_by_id, resolve_modrinth_latest_version, pick_preferred_modrinth_version, build_modrinth_facets, ModrinthVersion, ModrinthFile}` — Modrinth v2 browsing (empty query = popular downloads), exact-version vs all-versions toggle, category filtering, pagination, version listing, and stable-release preference.
- `hangar::{search_hangar, list_hangar_versions, resolve_hangar_latest, HangarDownloadArtifact}` — PaperMC Hangar popular browsing, exact-version filtering, version listings, and stable PAPER build resolver.
- `spiget::{search_spiget, list_spiget_versions, resolve_spiget_latest}` — SpigotMC free plugin storefront browsing, icon resolution, version listing, and `.jar` downloads via Spiget v2 API.

## 3. Dependencies & Data Flow
- Uses `reqwest` (`rustls-tls-webpki-roots`, `rustls-tls-native-roots`), `futures-util`, `sha2`, `hex`, and `url`.
- Invoked by `application::app_service`, `infrastructure::crossplay::installer`, `infrastructure::process::jvm_provisioner`, and `infrastructure::backup::gdrive`.

## 4. Key Invariants & Edge Cases
- `download_file_with_speed` uses `read_timeout` (never a hard total timeout that kills slow downloads), splits `>= 4 MiB` `Accept-Ranges: bytes` files across 6 independent HTTP/1.1 sockets into resumable `.chunk.<idx>` files, merges + verifies SHA256 into `.part`, deletes corrupt artifacts on mismatch, and atomically renames on completion.
- `download_engine_artifact` checks `<app_data_dir>/cache/engines` (re-verifying SHA256 when known) to avoid re-downloading identical engine builds.
- `pick_preferred_modrinth_version` & `resolve_modrinth_latest_version` ALWAYS prefer `version_type == "release"` over `beta`/`alpha` SNAPSHOT dev builds (preventing unstable SNAPSHOT protocol regressions like `ViaVersion 5.13.3-SNAPSHOT` crafting crashes on Paper 26.3).

## 5. File Map
- `mod.rs` — Exports provider submodules.
- `http.rs` — Shared `HttpClient` and SHA256-verifying streaming downloader.
- `engines.rs` — Official API resolvers for all 9 supported Minecraft server engines.
- `modrinth.rs` — Modrinth v2 API search, popular browse, version picker, and stable release resolver.
- `hangar.rs` — PaperMC Hangar v1 API search, popular browse, version picker, and artifact lookup.
- `spiget.rs` — SpigotMC (Spiget v2) free plugin browser, version listing, and direct download resolver.
