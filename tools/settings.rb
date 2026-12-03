# frozen_string_literal: true

require 'rbconfig'

module ToolSettings
  TOOLS = { 'rust-audit' => File.expand_path('rust-audit', __dir__) }.freeze
  TARGET_DIR = 'target'
  BUILD_ARGS = ['--workspace'].freeze
  ARTIFACTS = nil # Detect workspace binaries; use [] for a library or explicit relative paths for cross builds.
  INSTALL_TARGETS = { 'target/release/dider' => File.expand_path('~/bin/dider') }.freeze
  VERSION_FILE = 'Cargo.toml'
  VERSION_SECTION = 'package' # Set workspace.package for an inherited workspace version.
  VERSION_UPDATE = [].freeze
  RELEASE_TAG = true
  BUMP_STATE = '.bump_state.json'
  BENCHMARK = ['tools/benchmark', '--rust-only'].freeze
  DEEP_TEST = ['tools/test_deep'].freeze
  GEIGER_REVIEW = false # Optional unsafe-usage inventory; explicitly enable to include it in the full gate.
  MEDIUM_BUDGET = 15
  FAST_CHECKS = [['tools/check_tooling', '--fast'].freeze].freeze
  MEDIUM_CHECKS = [['tools/check_tooling', '--medium'].freeze].freeze
  FULL_CHECKS = [
    [RbConfig.ruby, '-I', 'test', '-e', 'ARGV.each { |path| require File.expand_path(path) }',
     'test/tooling_lifecycle_test.rb', 'test/tooling_language_test.rb', 'test/tooling_audit_test.rb'].freeze,
    ['tools/check_tooling', '--full'].freeze
  ].freeze
  VERIFICATION_INPUTS = ['.cargo/**/*', 'rust-toolchain*'].freeze
end
