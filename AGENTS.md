# Agent Instructions for Maintaining `dider`

This file provides architectural guidelines, invariants, and instructions for future agentic or human maintainers of the `dider` repository.

## 1. Core Architecture & Repository Layout
- **Active Implementation**: Rust (`src/`, `Cargo.toml`). High-performance native binary compiled with Cargo.
  - Dependencies: `biblatex`, `nom-bibtex`, `clap`, `reqwest`, `tokio`, `serde`, `strsim`, `colored`, etc.
  - CLI binary: `dider`.
- **Legacy Implementation**: Ruby (`ruby/`). Preserved under `ruby/` including original `lib/`, `exe/`, `spec/`, and legacy `tools/`.
- **Parsing Strategy**: Dual-engine parsing in Rust (`biblatex` & `nom-bibtex`), preserving macros and LaTeX entities.

## 2. Rust Engineering Standards & Invariants
- **Authoritative Guidelines**: All Rust code must strictly adhere to the architecture, cognitive complexity boundaries (nesting depth <= 4, decision branches <= 15), tiered function limits, and quality rules enforced by `tools/rust-audit`.
- **Rationale**: Consult `tools/rust-audit` and `tools/rust_function_scanner.rb` for cognitive load foundations, borrow-checker anti-decomposition constraints, and sizing limits.
- **Function Sizing & Cognitive Tiering**:
  - Standard Logic: Comfort 20–60 lines, Soft warn 80 lines, Hard limit 110 lines.
  - Declarative Builders / CLI: Comfort 40–100 lines, Hard limit 160 lines.
  - Match & Route Dispatchers: Comfort 50–120 lines, Hard limit 200 lines.
  - Integration & Unit Tests: Comfort 50–150 lines, Hard limit 250 lines.
- **File Sizing & Test Colocation**:
  - Files <= 800 lines: Unit tests permitted inline in `#[cfg(test)] mod tests { ... }`.
  - Files 800–1100 lines: Companion `*_tests.rs` recommended if tests > 150 lines.
  - Files > 1100 lines: Companion `*_tests.rs` strictly enforced (`#[cfg(test)] #[path = "foo_tests.rs"] mod tests;`).
- **No Hidden Commands or Legacy Aliases**: Do NOT add hidden commands (`hide = true`), legacy shims, or unadvertised aliases. Backward compatibility is explicitly NOT a consideration for the time being. The CLI hierarchy must remain pure, canonical, and minimal.
- **Testing & Specs**: Maintain test coverage using `cargo test`, and preserve the immutable `SPECS.md` key generation contract.
- **Validation**: Enforce compliance before committing using `tools/gate --medium` (including strict Rust audit and Clippy).

## 3. The `SPECS.md` Contract
`SPECS.md` is the immutable specification for BibTeX formatting and key generation. Any changes to key generation logic (`src/key_generator.rs` or `ruby/lib/dider/key_generator.rb`) must perfectly align with `SPECS.md`.

## 4. Development Workflow & Automated Tooling (Rust)

Workflow helpers and the Rust auditor are copied into `tools/`; they never load the live standards checkout.
Read `tools/settings.rb` for artifact layout, checks, milestone suites, and the authorized installation target.

| Command | Behavior |
|---------|----------|
| `rtk proxy tools/build` | Offline, locked release build inside the repository. |
| `rtk proxy tools/lint` | Formatting, Clippy, and strict repository-local Rust audit. |
| `rtk proxy tools/test` | Offline, locked all-target Rust tests. |
| `rtk proxy tools/gate` / `rtk proxy tools/check` | Fast gate (also `--fast`): formatting, Rust/Ruby structural audits, Ruby syntax; no compilation or tests. |
| `rtk proxy tools/gate --medium` | Fast checks plus Clippy and RuboCop; fifteen-second deadline, timeout fails. |
| `rtk proxy tools/gate --full` | Medium checks without deadline, all Rust/workflow tests, dependency analyzers, Ruby clone review, and one release build. |
| `rtk proxy tools/commit [--full] <message>` | Medium-gated local commit (full on request); never pushes. |
| `rtk proxy tools/snapshot [message]` | Requested ungated local checkpoint. |
| `rtk proxy tools/bump [major\|minor\|patch]` | Require clean tree/upstream, update version and lockfile, run full gate, commit, tag, atomically push, verify remote SHAs. |
| `rtk proxy tools/bump --resume` | Resume an inspected interrupted release without incrementing the version again. |
| `rtk proxy tools/install [dider]` | Build and copy only the declared target to `~/bin/dider`; verify bytes and executable permissions. |
| `rtk proxy tools/release [--no-install] <message>` | Commit, publish a patch release, and install `dider`; `--no-install` skips installation. |

Missing required analyzers and failed stages are fatal. Tool bootstrap is separately authorized.
Medium is intended for incremental checks with compiler caches populated. A cold build may exceed its fifteen-second
budget; use `tools/gate --full` to complete compilation and validation. Timeouts kill the check process group and
never count as successful verification. All tiers stream command output and report step/total elapsed times.
Cargo-geiger is an optional unsafe-usage inventory and is not required by the current Rust standards.
`GEIGER_REVIEW = false` in `tools/settings.rb` disables it by default. Set it to `true` to include it in the full gate;
then missing tools and analyzer failures are fatal. Rust safety rules and all other required checks remain enforced.
Verification binds HEAD, source/configuration inputs, tool identities, and environment; never edit records to bypass checks.
Interrupted releases retain `.git/tooling-release.json`; inspect and repair the failure before `--resume`.
The configured benchmark runs on every fifth bump and deep integration tests on every twentieth bump.
Run `tools/test_network`, `tools/test_deep`, or `tools/benchmark --rust-only` independently when needed.
`tools/test_long` runs the full gate before benchmarks and external toolchain tests.
Cargo's offline mode prevents dependency downloads; it does not prohibit a test's own network access.
Installation requests authorize only the declared repository target; keep sandboxing and approval review enabled.

9. **`tools/audit` (Adversarial Multi-Lens Code Review & Soundness Audit)**:
   - Deep logical and soundness audit targeting domain pillars rather than trivial linter issues.
   - 6 Specialized Lenses: `systems` (concurrency & async), `security` (injection, permissions, ReDoS), `correctness` (`SPECS.md` & idempotency), `resilience` (timeouts, backoff, error swallowing), `performance` ($O(N^2)$ complexity, allocation hotspots), `cli` (one canonical interface, anti-alias-bloat, -h <= 21 lines, -h vs -E symmetry, styling).
   - Multi-Backend (`-b, --backend`): Supports `gemini` (Gemini 3.8 Flash High via `bws run`), `claude` CLI, `codex` CLI (`gpt-5.6-sol`), and direct `openai_api` (`OPENAI_API_KEY`). `auto` intelligently routes profiles by domain strength (Claude for `security`, `correctness`, `resilience`, `cli`; Codex for `systems`, `performance`).
   - Tiered Execution (`-t, --tier`): `--tier tier0` (ultra-fast Gemini Flash workhorse), `--tier standard` (everyday Tier 1 runs using `claude-sonnet-5`), and `--tier deep` (flagship Tier 2 runs using `claude-opus-5` or `gpt-5.6-sol`).
   - Supports scanning directories (`./tools/audit -p security src/`), single files (`./tools/audit src/downloader.rs`), or git diffs via stdin (`git diff | ./tools/audit`).
10. **`tools/review_cycle` (Autonomous Adversarial Review & Self-Healing Loop)**:
   - Single-command orchestration executing the complete review, plan, run-wild remediation, quality gate verification, reinstall, post-work summary, and artifact archiving cycle.
   - Full portable specification & architecture: [`tools/REVIEW_CYCLE.md`](tools/REVIEW_CYCLE.md).
   - Export agent documentation to any repo via `./tools/review_cycle --agents-doc >> AGENTS.md`.
   - **4:2:1 Pyramid Model Cadence**: Automatically rotates models in a 7-step cycle `[Flash, Flash, Tier 1, Flash, Flash, Tier 1, Tier 2]` (4 Gemini Flash : 2 Claude Sonnet/Codex : 1 Claude Opus). This ensures high-frequency defect clearing at zero marginal cost before engaging flagship reasoning tiers.
   - Multi-Profile Balancing: Round-robins across the 6 audit lenses. Because 6 lenses and 7 cadence steps are coprime ($\gcd(6, 7) = 1$), every lens is audited by every model tier over a 42-cycle non-repeating sequence. State is persisted in `.review_state.json`.
   - Runs `./tools/audit`, captures defects in `reviews/<NUM>_<profile>.md`, dispatches `bws gw` + `agy-run-wild` to formulate `reviews/<NUM>_<profile>_plan.md` and implement fixes, auto-squash-merges, verifies with `./tools/gate`, reinstalls `dider`, generates concise post-work summary in `reviews/<NUM>_summary.md`, archives all artifacts into `reviews/archive/`, commits cycle state, and pushes to remote (bypassable with `--no-push`).
   - Supports continuous looping until all 6 profiles pass cleanly (`./tools/review_cycle --loop`).

## 5. Legacy Ruby Implementation
The legacy Ruby gem and its workflow scripts are preserved under `ruby/`. For guidelines, developer acceleration tools (`rubocop-daemon`, `rufo`), and workflows specific to maintaining the Ruby codebase, see [`ruby/AGENTS.md`](ruby/AGENTS.md).

## 6. Agent Batching & Efficiency Guidelines
- **Autonomous Batching**: Combine file edits, test additions, and verification (`tools/gate`) within a single turn rather than requesting piecemeal interactive confirmations.
- **Fast Feedback**: Use `tools/gate` for routine verification. Avoid running the full external `btac` benchmark repeatedly during active feature development.
