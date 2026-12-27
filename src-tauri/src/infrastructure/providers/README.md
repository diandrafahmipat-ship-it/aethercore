# Package: `src-tauri/src/infrastructure/providers`

## 1. Purpose
Provides resilient async HTTP streaming downloads (with atomic `.part` writes and SHA256 validation) and upstream API clients for Minecraft server engines, Modrinth, and PaperMC Hangar.

## 2. Public Interface / Exports
- `http::HttpClient` — Shared `reqwest` rustls client with `get_json` and `download_file` (streaming + live SHA256 + progress callback).
- `engines::{ResolvedEngineArtifact, fetch_engine_versions, resolve_engine_artifact, download_engine_artifact}` — Dynamic version & artifact resolver for Paper, Purpur, Folia, Spigot, CraftBukkit, Fabric, Forge, NeoForge, and Vanilla.
- `modrinth::{search_modrinth, resolve_modrinth_latest_version, ModrinthVersion, ModrinthFile}` — Modrinth v2 filtered search and required dependency discovery.
- `hangar::{search_hangar, resolve_hangar_latest, HangarDownloadArtifact}` — PaperMC Hangar search and latest PAPER build download resolver.

## 3. Dependencies & Data Flow
- Uses `reqwest` (`rustls-tls`), `futures-util`, `sha2`, `hex`, and `url`.
- Invoked by `application::app_service`, `infrastructure::crossplay::installer`, `infrastructure::process::jvm_provisioner`, and `infrastructure::backup::gdrive`.

## 4. Key Invariants & Edge Cases
- `download_file` ALWAYS writes to a `.part` file first, verifies SHA256 when supplied, deletes corrupt downloads on mismatch, and atomically renames on completion.
- `resolve_modrinth_latest_version` gracefully relaxes exact MC version matching for Paper/Spigot plugins that work across minor versions when an exact-version build is not listed.

## 5. File Map
- `mod.rs` — Exports provider submodules.
- `http.rs` — Shared `HttpClient` and SHA256-verifying streaming downloader.
- `engines.rs` — Official API resolvers for all 9 supported Minecraft server engines.
- `modrinth.rs` — Modrinth v2 API search and dependency-aware version lookup.
- `hangar.rs` — PaperMC Hangar v1 API search and artifact lookup.
