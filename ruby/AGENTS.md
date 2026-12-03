# Agent Instructions for Maintaining `dider` (Ruby Legacy Implementation)

This file provides architectural guidelines, invariants, and instructions for future maintainers working on the legacy Ruby implementation of `dider` under `ruby/`.

## 1. Core Architecture
- **Language**: Ruby (>= 3.0)
- **Primary Dependencies**: `bibtex-ruby`, `latex-decode`, `fuzzy-string-match`, `tty-prompt`, `tty-table`, `colorize`, `rubocop`, `rspec`.
- **Namespace**: `Dider`
- **Parsing Strategy**: AST-level parsing via `bibtex-ruby`. This preserves `@string` macros and LaTeX entities.

## 2. Invariants & Rules
- **Method Length**: Strictly enforce a maximum of 80 lines per function. Do not compromise on this. Extract logic into helper classes or modules.
- **Dependency Rule**: Prefer existing, mature gems to custom string manipulation or web scraping code. For API interactions (like DBLP), use standard HTTP clients (`net/http` or `uri`), relying on JSON APIs.
- **Testing**: Maintain test coverage using `rspec` (configured in `tools/test.sh`).
- **Code Style**: Maintain RuboCop compliance. Run `tools/gate` after edits.

## 3. The `SPECS.md` Contract
`../SPECS.md` is the immutable specification for BibTeX formatting and key generation. Any changes to key generation logic (`lib/dider/key_generator.rb`) must perfectly align with `../SPECS.md`.

## 4. Development Workflow & Automated Tooling (`ruby/tools/`)
Always use the workflow scripts in `ruby/tools/` when maintaining this codebase:

1. **`tools/test_light` / `tools/gate` (Light Test Suite)**:
   - Single-command fast check: runs `rubocop -a` (safe autocorrect), verifies 0 offenses, and executes the entire RSpec suite in ~3 seconds.
   - Automatically detects and leverages `rubocop-daemon` if running to execute linting in 100ms.
   - Run `./tools/test_light` continuously on every edit.
2. **`tools/test_long` (Long / Deep Integration Suite)**:
   - Runs `./tools/gate` followed by the full external benchmark comparison against Python's `btac` across live fixtures.
3. **`tools/benchmark` (Performance & Accuracy Verification)**:
   - Full head-to-head comparison of Ruby `dider` with Python's `btac`: `./tools/benchmark`
   - **Fast Mode**: `./tools/benchmark --ruby-only` (or `--skip-btac`).
4. **`tools/install`**:
   - Rebuilds and installs the local gem cleanly into the user's environment.
5. **`tools/bump`**:
   - Bumps version numbers in `lib/dider/version.rb`, updates `../CHANGELOG.md`, tags releases, and runs `git push --follow-tags`.
6. **`tools/commit`**:
   - Runs `ruby/tools/gate`, stages changes, creates a git commit, and pushes to remote.

## 5. Local Developer Tooling & Acceleration
The user's environment has been pre-configured with several developer acceleration tools:

- **`rubocop-daemon`**: Pre-warmed RuboCop daemon running in memory. Executing via `rubocop-daemon exec -- <args>` avoids Ruby startup latency.
- **`rufo`**: Instant Ruby code formatter. Formats files in ~10ms (`rufo <file.rb>`).
- **`pry`**: Interactive REPL with syntax highlighting and runtime inspection.
- **Shell PATHs**: The Ruby gem binary directory (`~/.local/share/gem/ruby/3.3.0/bin`) is pre-configured in `$PATH`.
- **Gemini Key Auto-Discovery**: `$GEMINI_API_KEY` is automatically loaded from `~/.config/gemini/api_key` and dynamically resolved in `Dider::Config`.
