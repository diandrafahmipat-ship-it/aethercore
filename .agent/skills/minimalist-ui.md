# Minimalist Desktop UI Standards — AetherCore

## Aesthetic Direction (Warm Obsidian / Charcoal)
Inspired by Linear, Raycast, and Warp:
- **Color Palette (Strict 60-30-10):**
  - Canvas background (60%): `#0C0D10`
  - Elevated surfaces / cards (30%): `#14161B`, interactive elevation `#1B1E25`, hover `#222630`
  - Hairline borders: `rgba(255, 255, 255, 0.07)` (focus/hover `rgba(255, 255, 255, 0.14)`)
  - Primary text: `#F3F4F6`, secondary text: `#9CA3AF`, muted: `#6B7280`
  - Semantic accents (10% max):
    - Healthy / Online: Emerald `#22C55E`
    - Starting / Pending / Warning: Amber `#F59E0B`
    - Stopped / Error / Danger: Rose `#EF4444`
    - Neutral brand action: Crisp white/slate `#E5E7EB` or subtle steel `#38BDF8` only for data indicators — NO neon purple/pink gradients, NO glowing borders, NO cluttered bento grids.
- **Typography:**
  - UI: `Inter`, system-ui sans-serif with tight headings and crisp weight hierarchy (`500`/`600`).
  - Technical / Telemetry / Console / IP: `JetBrains Mono`, `Fira Code`, monospace.
  - All numeric telemetry (TPS, RAM, CPU%, temperatures, ports, sizes) MUST use `font-variant-numeric: tabular-nums`.
- **Interaction & Layout:**
  - Slim left server rail (`248px`) with live status dots and `+ New Server`.
  - Clean top server action bar: name, Engine + Version pill, Start/Stop/Restart buttons, Tunnel status badge, and Pending Changes banner when staged mods await restart.
  - Smooth, subtle Framer Motion transitions (duration `140ms–200ms`, zero bouncy gimmicks).
  - Virtualized console output for zero UI jank even with 10,000+ log lines.
  - Zero `any` in TypeScript (`strict: true`).
