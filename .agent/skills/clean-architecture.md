# Clean / Hexagonal Architecture & AI-First Documentation Standards

## Layer Rules
1. `domain/`: Pure Rust entities, value objects, errors, and repository/service trait ports. Zero dependency on Tauri, reqwest, or SQLite.
2. `application/`: Orchestration use cases (server lifecycle, backup pipeline, mod staging, watchdog, scheduled restarts). Depends only on `domain/` traits and explicit infrastructure adapters.
3. `infrastructure/`: Concrete implementations (`process`, `providers`, `crossplay`, `networking`, `backup`, `storage`, `telemetry`).
4. `presentation/`: Thin Tauri IPC command handlers, event emission wrappers, and camelCase DTOs. No business logic inside command handlers.
5. Frontend `src/`: Feature-sliced modules (`features/*`), reusable UI primitives (`components/`), typed IPC bridge (`services/`), hooks (`hooks/`), and Zustand stores (`stores/`).

## AI-First Context Indexing Requirement
- Maintain `AGENTS.md` at repository root as the master map.
- Every package directory in `src-tauri/src/*` (including every `infrastructure/*` subdir) and `src/{components,features/*,services,stores}` MUST have a concise `README.md` containing:
  1. Purpose
  2. Public Interface / Exports
  3. Dependencies & Data Flow
  4. Key Invariants & Edge Cases
  5. File Map
