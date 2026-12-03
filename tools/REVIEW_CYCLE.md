# Autonomous Review Cycle & Remediation Engine (`tools/review_cycle`)

`tools/review_cycle` is a single-command orchestration engine for continuous, autonomous adversarial code review, planning, sandbox remediation, quality gate verification, artifact archiving, and remote repository synchronization.

This document provides the complete, self-contained architecture and invariants for both human developers and autonomous AI maintainers. It is designed to be fully portable across repositories.

---

## 1. Pipeline Architecture

Every review cycle executes a 5-phase closed-loop workflow:

```
                  ┌─────────────────────────────────────┐
                  │ Phase 1: Multi-Lens Adversarial Audit │
                  │  (tools/audit: systems/security/...) │
                  └──────────────────┬──────────────────┘
                                     │
                        Defects > 0? │ (0 defects -> record & finish)
                                     ▼
                  ┌─────────────────────────────────────┐
                  │ Phase 2: Isolated Sandbox Remediation│
                  │   (bws gw -b fix-branch -- agy...)  │
                  │    - Formulate architectural plan   │
                  │    - Apply code fixes               │
                  │    - Auto-squash-merge to branch    │
                  └──────────────────┬──────────────────┘
                                     │
                                     ▼
                  ┌─────────────────────────────────────┐
                  │ Phase 3: Quality Gate Verification  │
                  │   (tools/gate or --gate-cmd)        │
                  │   Optional: reinstall binary        │
                  └──────────────────┬──────────────────┘
                                     │
                                     ▼
                  ┌─────────────────────────────────────┐
                  │ Phase 4: Post-Work Summary Output   │
                  │   - Format reviews/<NUM>_summary.md │
                  │   - Display summary banner in stdout│
                  └──────────────────┬──────────────────┘
                                     │
                                     ▼
                  ┌─────────────────────────────────────┐
                  │ Phase 5: Archiving & Git Sync       │
                  │   - Move artifacts to archive/      │
                  │   - Persist state (.review_state)   │
                  │   - git commit & git push           │
                  └─────────────────────────────────────┘
```

---

## 2. Multi-Lens Audit Profiles

The engine evaluates the codebase across 6 distinct domain lenses:

| Profile | Domain Pillar | Primary Focus Area | Backend Affinity |
| :--- | :--- | :--- | :--- |
| `systems` | Systems & Concurrency | Deadlocks, race conditions, atomic writes, memory safety, async task cancellation leaks | Codex / Claude |
| `security` | Security & Boundaries | Path traversal, shell/macro injection, ReDoS, credential leaks, unbounded network buffers | Claude |
| `correctness` | Domain Specifications | Spec compliance, idempotency, macro preservation, lossy field conversions | Claude |
| `resilience` | Network & Errors | HTTP 429/503 retry backoff with jitter, socket timeouts, silent error swallowing (`.ok()`) | Claude |
| `performance` | Complexity & Efficiency | $O(N^2)$ cross-entry comparisons, excessive heap allocations, unbuffered I/O | Codex |
| `cli` | CLI Ergonomics & Help | One canonical interface, anti-alias-bloat, concise -h (<= 21 lines), -h vs -E symmetry, visual styling | Claude |

---

## 3. 4:2:1 Pyramid Model Cadence

To optimize reasoning power against marginal token cost, `tools/review_cycle` rotates models across a repeating 7-step sequence:

$$\text{Cadence} = [\text{Flash}, \text{Flash}, \text{Tier 1}, \text{Flash}, \text{Flash}, \text{Tier 1}, \text{Tier 2}]$$

- **Tier 0 (Gemini 3.8 Flash)**: High-speed workhorse for rapid defect discovery.
- **Tier 1 (Claude 3.7 Sonnet / Codex)**: Standard model for complex systems analysis.
- **Tier 2 (Claude 3.7 Opus / Deep Reasoning)**: Flagship tier for high-depth architectural audits.

Because the 6 audit lenses and the 7 cadence steps are coprime ($gcd(6, 7) = 1$), every lens is audited by every model tier over a 42-cycle non-repeating sequence. State is tracked in `.review_state.json`.

---

## 4. Artifact Conventions & Lifecycle

All review artifacts are organized under `reviews/`:

```
reviews/
├── 005_correctness.md         # Active cycle review report (auditor findings)
├── 005_correctness_plan.md    # Remediation architecture & implementation plan
├── 005_summary.md             # Concise post-work summary (issues + mitigations)
└── archive/                   # Permanent archive of completed cycles
    ├── 001.md
    ├── 001_plan.md
    ├── 004_correctness.md
    ├── 004_correctness_plan.md
    └── 004_summary.md
```

### Post-Work Summary Format (`reviews/<NUM>_summary.md`)
```markdown
# Review Cycle 005 Summary (Lens: correctness)

- **Round**: 005
- **Focus Lens**: `correctness`
- **Auditor**: Claude / Codex (Tier 1 Standard)
- **Issues Found**: 4
- **Status**: Remediated & Verified

## Issues & Mitigations

1. **Issue**: Panics on single-character quote `"` due to invalid slice (`src/formatter.rs`)
   - **Mitigation**: Add length check `raw.len() >= 2` before slicing quote-wrapped strings
2. **Issue**: Macro and preamble blocks silently dropped during format (`src/parser.rs`)
   - **Mitigation**: Add first-class AST preservation for macros/preambles in `BibDatabase`
```

---

## 5. Portability & Dependencies

`tools/review_cycle` is language-agnostic and relies on standard developer tooling:

- **Runtime**: Ruby >= 3.0 (uses standard libraries: `optparse`, `fileutils`, `pty`, `open3`, `json`).
- **Sandboxing**: `bws` (Bubblewrap sandbox) and `agy-run-wild` (autonomous agent runner).
- **Audit Engine**: `tools/audit`.
- **Quality Gate**: Configurable via `--gate-cmd <CMD>` or `GATE_CMD` env var (defaults to `tools/gate` if present; skips cleanly if neither is configured).
- **Optional Install**: Rebuilds binary via `tools/install` if present and executable.

### Importing to a New Project

1. Copy `tools/review_cycle` and `tools/REVIEW_CYCLE.md` into your project's `tools/` directory.
2. Export agent instructions into your project's `AGENTS.md`:
   ```bash
   ./tools/review_cycle --agents-doc >> AGENTS.md
   ```
3. Set your quality gate command (e.g. `export GATE_CMD="cargo test"` or `npm test` or `pytest`).
4. Run a single cycle or continuous loop:
   ```bash
   ./tools/review_cycle
   ./tools/review_cycle --loop
   ```

---

## 6. CLI Usage & Flags

```
Usage: ./tools/review_cycle [options]
    -p, --profile PROFILE            Audit profile (auto|random|systems|security|correctness|resilience|performance|cli, default: auto)
    -b, --backend BACKEND            Override backend (auto|gemini|claude|codex|openai_api)
    -T, --tier TIER                  Override model tier (tier0|standard|deep)
    -c, --cadence TYPE               Model rotation cadence (pyramid|fixed, default: pyramid)
    -l, --loop                       Continuously run review cycles across profiles until all pass clean
    -m, --max-cycles N               Maximum review cycles when looping (default: 7)
    -t, --target PATH                Target directory or file for audit (default: src/, or AUDIT_TARGET env)
    -e, --effort LEVEL               Effort level for agy-run-wild (low|medium|high, default: high)
        --max-diff-lines N           Maximum diff lines allowed before warning or aborting (default: 800)
        --strict-diff                Roll back and abort cycle if remediation diff exceeds max-diff-lines
        --skip-diff-audit            Skip differential re-audit of remediation diff
        --gate-cmd CMD               Command or script to run for quality gate (default: tools/gate if present)
        --skip-gate                  Skip pre-flight quality gate verification
        --dry-run                    Run audit and create review report without dispatching remediation
        --keep-reviews               Do not move completed reviews to reviews/archive/
        --no-push                    Do not push commits to remote after review cycle completion
        --status                     Display current rotation state, cadence step, and cycle history
        --reset-state                Reset review state machine (.review_state.json) to initial state
        --agents-doc, --help-agent   Print AGENTS.md documentation block for review_cycle and exit
    -h, --help                       Show this help message
```

---

## 7. Invariants for AI Maintainers

1. **Function Sizing Hard Limit**: No method in `tools/review_cycle` may exceed **80 lines**. Decompose helpers in place.
2. **File Sizing Comfort Metric**: Target **300–700 lines** (comfort threshold), soft warning at 800 lines, hard limit 1100 lines.
3. **Transactional Reversibility**: Automatically rolls back via `git reset --hard` and `git clean -fd` if the sandbox or post-merge quality gate fails, preventing broken code on the working branch.
4. **Mandatory Regression Tests**: Every remediated defect must introduce or update at least one automated unit test validating the fix.
5. **Differential Verification**: Post-remediation diffs are checked for size limits and re-audited via fast differential audit.
6. **Crash Consistency**: Defer state advancements until audit succeeds; atomic archiving and git commits for state persistence.
7. **Autonomous Triage**: The runner automatically answers interactive sandbox merge prompts (`[s] Squash-merge`).
