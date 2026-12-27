# Package: `src/hooks`

## 1. Purpose
Bridges asynchronous Tauri backend event channels (`aethercore://*`) into React lifecycle subscriptions and Zustand state updates.

## 2. Public Interface / Exports
- `useTauriEvents()` — Registers listeners for all 9 backend event channels and guarantees clean unsubscription on unmount.

## 3. Dependencies & Data Flow
- Uses `@tauri-apps/api/event`, `src/services/api.ts`, and `src/stores/useStudioStore.ts`.
- Mounted once at the root in `src/App.tsx`.

## 4. Key Invariants & Edge Cases
- Guards against React 19 StrictMode double-mount using a `cancelled` flag so stale async listeners are immediately torn down without duplicate events.
- No-ops cleanly in non-Tauri browser/Vitest environments via `isTauriRuntime()`.

## 5. File Map
- `useTauriEvents.ts` — Multi-channel Tauri event listener hook.
