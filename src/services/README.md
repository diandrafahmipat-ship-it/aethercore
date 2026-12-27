# Package: `src/services`

## 1. Purpose
Owns the strictly typed TypeScript <-> Rust IPC contract definitions and Tauri command/dialog/opener wrappers.

## 2. Public Interface / Exports
- `types.ts` — Exact 1:1 camelCase TypeScript interfaces and discriminated unions matching Rust `domain` & `presentation` serde types.
- `api.ts` — `api` object exposing typed methods for every Tauri command, `formatIpcError`, `isTauriRuntime`, native file pickers (`pickJarFiles`, `pickWorldSource`, `pickSavePath`), and `openExternalUrl`.

## 3. Dependencies & Data Flow
- Depends on `@tauri-apps/api/core`, `@tauri-apps/plugin-dialog`, and `@tauri-apps/plugin-opener`.
- Consumed by `src/stores/useStudioStore.ts` and all `src/features/*` components.

## 4. Key Invariants & Edge Cases
- Zero `any` allowed (`tsconfig.json` has `strict: true`).
- Every Rust IPC command change MUST be mirrored in `types.ts` and `api.ts` simultaneously.
- `isTauriRuntime()` guards calls when running in Vite/jsdom unit test environments outside the desktop webview.

## 5. File Map
- `types.ts` — Synchronized Rust <-> TypeScript domain & event schema types.
- `api.ts` — Typed Tauri `invoke` client, error formatter, native dialogs, and URL opener.
