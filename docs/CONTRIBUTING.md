# Contributing to AetherCore

## 1. Engineering Standards

### Rust Backend (`src-tauri/`)
- **Zero Panics in Production:** Never call `.unwrap()`, `.expect()`, `panic!()`, or `todo!()` outside `#[cfg(test)]` or `tests/`. Return typed `DomainError` variants mapped cleanly to `IpcError`.
- **Hexagonal Boundaries:**
  - `domain/` must not import `tauri`, `reqwest`, or `rusqlite`.
  - `presentation/commands.rs` must stay thin — delegate all business logic to `application/`.
- **Security First:** Validate every archive entry and relative path with `domain::security::sanitize_relative_path` + `ensure_contained_path`. Sanitize console inputs and JVM args.
- **Lint Gate:** Every PR must pass `cargo clippy --all-targets -- -D warnings` and `cargo test`.

### Frontend (`src/`)
- **Strict TypeScript:** `strict: true`, zero `any`, zero `@ts-ignore`.
- **IPC Contract Parity:** Whenever a Rust DTO changes in `domain/` or `presentation/dto.rs`, update `src/services/types.ts` in the same commit.
- **Design System:** Preserve the Warm Obsidian palette (`#0C0D10`, `#14161B`, `#1B1E25`), hairline borders, semantic status accents (Emerald/Amber/Rose), and `tabular-nums` for numeric readouts.
- **Test Gate:** Must pass `npm run typecheck`, `npm run test`, and `npm run build`.

## 2. AI-First Documentation Rule
Whenever you add or rename a file inside any package directory, update that directory's `README.md` (File Map, Public Interface, and Key Invariants) and `AGENTS.md` if a new module is introduced.

## 3. Commit Conventions
Follow [Conventional Commits](https://www.conventionalcommits.org/):
- `feat(crossplay): add custom floodgate prefix validation`
- `fix(backup): handle empty world directory cleanly`
- `docs(ops): update logind lid-switch notes`
- `test(staging): verify atomic jar swap after restart`
