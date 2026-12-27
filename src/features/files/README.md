# `src/features/files`

## Purpose
Aternos-style full built-in server file manager allowing users to browse `<server_dir>`, upload external mods/plugins/configs, create folders or files, edit YAML/JSON/properties files inline, rename, delete, and open directories in the host OS File Explorer.

## Public Interface / Exports
- [`FilesTab`](FilesTab.tsx): Main Files workspace tab mounted in `App.tsx` and linked from `ServerHeader.tsx`.

## Dependencies & Data Flow
- Calls `api.listServerFiles`, `api.createServerDirectory`, `api.readServerTextFile`, `api.writeServerTextFile`, `api.renameServerEntry`, `api.deleteServerEntry`, `api.uploadFilesToServerDir`, `api.openServerFolderInOs`, and `api.pickAnyFiles`.
- Triggers `refreshServers()` when uploaded `.jar` files into `plugins/` or `mods/` are automatically routed into Smart Hot-Staging while the server is online.

## Key Invariants & Edge Cases
- Every path operation is confined to `<server_dir>` by backend `ensure_contained_path`; `.aethercore/` internal directory is hidden from casual deletion.
- Inline text editor supports `Ctrl+S` / `Cmd+S`, warns on unsaved changes before closing, and blocks binary/oversized (>2 MiB) files cleanly.

## File Map
- `FilesTab.tsx` — Directory table, quick folder shortcuts, breadcrumbs, upload toolbar, inline rename/create, and modal text editor.
