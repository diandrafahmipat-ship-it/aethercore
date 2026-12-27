# Package: `src/components`

## 1. Purpose
Provides reusable, Warm-Obsidian minimalist UI primitives and numeric formatters shared across all AetherCore studio views.

## 2. Public Interface / Exports
- `Button` — Minimalist desktop button with semantic variants (`primary`, `secondary`, `ghost`, `danger`, `emerald`, `amber`).
- `Toggle` — Linear-style accessible switch control (`role="switch"`).
- `StatusDot` — Semantic status indicator dot and optional label for `ServerStatus`.
- `MetricCard` — Compact `tabular-nums` telemetry tile with optional progress bar.
- `ToastStack` — Animated non-intrusive bottom-right status/thermal/staging notification stack.
- `EmptyState` — Clean onboarding canvas when no servers exist yet.
- `OnboardingTour` — 7-step interactive first-run full product tour with per-step skip, full-tour skip, spotlight highlights, and replay support.
- `TaskProgressPanel` & `GlobalProgressOverlay` — Live multi-step provisioning/download progress tracker with percentage, bytes, speed, ETA, roadmap checklist, and explicit next goal.
- `format::{formatBytes, formatDuration, formatNumber}` — Deterministic display formatters.

## 3. Dependencies & Data Flow
- Depends on `lucide-react`, `framer-motion`, `src/services/types.ts`, and `src/stores/useStudioStore.ts` (`ToastStack`, `OnboardingTour`, `GlobalProgressOverlay`, `EmptyState`).
- Imported by `src/App.tsx` and all `src/features/*` modules.

## 4. Key Invariants & Edge Cases
- Strictly enforces the 60-30-10 Warm Obsidian color system (`#0C0D10` / `#14161B` / `#1B1E25`) with hairline borders and zero neon gradients.
- All telemetry values apply `tabular-nums` to prevent horizontal jitter during 2-second metric refreshes.
- `OnboardingTour` persists completion in `localStorage` (`aethercore_onboarding_done_v1`) and always exposes both per-step skip and full-tour skip actions.

## 5. File Map
- `Button.tsx` — Semantic button primitive.
- `Toggle.tsx` — Switch toggle with label & description.
- `StatusDot.tsx` — Live status dot & label.
- `MetricCard.tsx` — Numeric telemetry tile with progress bar.
- `ToastStack.tsx` — Global toast notification renderer.
- `EmptyState.tsx` — First-run empty state screen.
- `OnboardingTour.tsx` — Interactive 7-step first-run tour overlay with skip controls.
- `TaskProgressPanel.tsx` — Live multi-step progress panel & floating global download overlay.
- `format.ts` — Byte, duration, and compact download count formatters.
