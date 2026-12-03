# Legacy Ruby Implementation of `dider`

This directory contains the original Ruby implementation of `dider`, preserved with its full test suite, documentation, and dedicated developer tooling.

## Directory Layout
- [`lib/`](lib/): Ruby gem source code under the `Dider` namespace.
- [`exe/`](exe/): Ruby executable CLI entrypoint (`exe/dider`).
- [`spec/`](spec/): RSpec unit and integration test suite.
- [`tools/`](tools/): Dedicated developer scripts for the Ruby gem.
- [`doc/`](doc/): Archived Ruby architectural plans and specifications:
  - [`doc/PLAN.md`](doc/PLAN.md): Original Ruby architecture, CLI subcommands, and roadmap.
  - [`doc/formatting_plan.md`](doc/formatting_plan.md): Specification for BibTeX indentation and canonical field ordering.

## Installation & Usage

Requires Ruby 3.0+.

```bash
cd ruby
bundle install
./tools/install
```

To run commands directly with Bundler without installing:
```bash
bundle exec exe/dider --help
bundle exec exe/dider format ../test_fixtures/benchmark_sample.bib
```

## Developer Quality Gate & Testing
All workflow scripts reside in [`ruby/tools/`](tools/):

- **Fast Check**: `./tools/gate` (runs RuboCop auto-correction and RSpec suite).
- **Light Tests**: `./tools/test_light`
- **Deep Tests**: `./tools/test_long` (runs `gate` + benchmark vs Python's `btac`).
- **Benchmark**: `./tools/benchmark --ruby-only`

See [`ruby/AGENTS.md`](AGENTS.md) for maintainer guidelines and acceleration tools.
