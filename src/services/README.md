# Package: `src/services`

## 1. Purpose
Owns the strictly typed TypeScript <-> Rust IPC contract definitions, Tauri command/dialog/opener wrappers, and the procedural Web Audio API calming interface audio engine.

## 2. Public Interface / Exports
- `types.ts` — Exact 1:1 camelCase TypeScript interfaces and discriminated unions matching Rust `domain` & `presentation` serde types (including Roles, RemoteAddonVersion, and ServerFileEntry).
- `api.ts` — `api` object exposing typed methods for every Tauri command, `formatIpcError`, `isTauriRuntime`, native file pickers (`pickJarFiles`, `pickAnyFiles`, `pickWorldSource`, `pickSavePath`), and `openExternalUrl`.
- `soundEngine.ts` — `soundEngine` singleton synthesizing soothing kalimba/marimba UI tones and an optional warm Cmaj9 ambient pad with zero external audio assets.

## 3. Dependencies & Data Flow
- Depends on `@tauri-apps/api/core`, `@tauri-apps/plugin-dialog`, `@tauri-apps/plugin-opener`, and browser Web Audio API.
- Consumed by `src/stores/useStudioStore.ts`, `src/components/*`, and all `src/features/*` components.

## 4. Key Invariants & Edge Cases
- Zero `any` allowed (`tsconfig.json` has `strict: true`).
- Every Rust IPC command change MUST be mirrored in `types.ts` and `api.ts` simultaneously.
- `isTauriRuntime()` guards calls when running in Vite/jsdom unit test environments outside the desktop webview.
- `soundEngine` degrades silently in headless/jsdom environments where `AudioContext` is absent and persists SFX mute/volume preferences in `localStorage`.

## 5. File Map
- `types.ts` — Synchronized Rust <-> TypeScript domain & event schema types.
- `api.ts` — Typed Tauri `invoke` client, error formatter, native dialogs, and URL opener.
- `soundEngine.ts` — Procedural Web Audio API soothing sound effects and optional calming ambient pad.
