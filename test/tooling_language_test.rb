# frozen_string_literal: true

require_relative 'tooling_fixture'

class RustLanguageTest < ToolingFixture
  LANGUAGE = 'rust'

  def test_fast_and_medium_tiers_exclude_slow_checks
    succeeds('gate')
    assert_includes trace, ['rust-audit', '--quiet', '--strict', '.']
    refute(trace.any? { |row| row.first == 'cargo' && %w[clippy test build].include?(row[1]) })
    refute(trace.any? { |row| %w[cargo-audit cargo-deny cargo-machete].include?(row.first) })
    reset_trace
    succeeds('gate', '--medium')
    assert(trace.any? { |row| row.first == 'cargo' && row[1] == 'clippy' })
    refute(trace.any? { |row| row.first == 'cargo' && %w[test build].include?(row[1]) })
    refute(trace.any? { |row| row.first == 'cargo-audit' })
    assert_match(/command failed/, fails('gate', '--medium', env: { 'FAIL' => 'cargo:clippy' }))
  end

  def test_medium_timeout_kills_running_check_and_cannot_verify_commit
    setting('MEDIUM_BUDGET', '2')
    write('slow.rb', "File.write('sleep.pid', Process.pid.to_s)\nsleep 30\n")
    setting('MEDIUM_CHECKS', "[[#{RbConfig.ruby.inspect}, 'slow.rb'].freeze].freeze")
    started = Process.clock_gettime(Process::CLOCK_MONOTONIC)
    assert_match(/exceeded its 2-second budget/, fails('commit', 'fix: timeout'))
    assert_operator Process.clock_gettime(Process::CLOCK_MONOTONIC) - started, :<, 4
    pid = Integer(File.read(File.join(@repo, 'sleep.pid')))
    assert_raises(Errno::ESRCH) { Process.kill(0, pid) }
    refute File.exist?(marker)
  end

  def test_fast_verification_cannot_replace_medium_commit_checks
    write('change.txt', 'hello')
    code = "require_relative 'tools/tooling'; Tooling.entry { Tooling.record('fast') }"
    out, err, status = Open3.capture3(@env, RbConfig.ruby, '-e', code, chdir: @repo)
    assert status.success?, "#{out}#{err}"
    fails('commit', 'fix: check', env: { 'FAIL' => 'cargo:clippy' })
    assert_equal 'initial', git('log', '-1', '--format=%s').strip
  end

  def test_full_gate_invokes_standalone_dependency_analyzers
    succeeds('gate', '--full')
    assert_includes trace, ['cargo-machete']
    refute(trace.any? { |row| row.first == 'cargo-geiger' })
  end

  def test_optional_geiger_is_required_and_fatal_when_enabled
    setting('GEIGER_REVIEW', 'true')
    succeeds('gate', '--full')
    geiger = trace.find { |row| row.first == 'cargo-geiger' }
    assert_includes geiger, '--locked'
    assert_includes geiger, '--offline'
    assert_match(/command failed/, fails('gate', '--full', env: { 'FAIL' => 'cargo-geiger' }))
    setting('TOOLS', "{ 'cargo-geiger' => '#{@tmp}/missing-geiger' }.freeze")
    assert_match(/required tool missing/, fails('gate', '--full'))
  end

  def real_cargo(*)
    out, err, status = Open3.capture3(@env.merge('REAL_LANGUAGE' => '1'), @env.fetch('REAL_CARGO'), *, chdir: @repo)
    assert status.success?, "#{out}#{err}"
  end

  def test_real_binary_library_and_workspace_builds
    FileUtils.rm(File.join(@repo, 'Cargo.lock'))
    real_cargo('generate-lockfile', '--offline')
    setting('TOOLS', "{ 'rust-audit' => '#{ROOT}/tools/rust-audit' }.freeze")
    succeeds('gate', '--full', env: { 'REAL_LANGUAGE' => '1' })
    assert File.executable?(File.join(@repo, 'target/release/fixture'))
    FileUtils.rm(File.join(@repo, 'src/main.rs'))
    write('src/lib.rs', "pub fn answer() -> u32 { 42 }\n")
    succeeds('build', env: { 'REAL_LANGUAGE' => '1' })
    write('Cargo.toml', "[workspace]\nmembers = [\"member\"]\nresolver = \"3\"\n\n[workspace.package]\nversion = \"1.2.3\"\n")
    write('member/Cargo.toml', "[package]\nname = \"member\"\nversion.workspace = true\nedition = \"2024\"\n")
    write('member/src/main.rs', "fn main() {}\n")
    setting('VERSION_SECTION', "'workspace.package'")
    real_cargo('generate-lockfile', '--offline')
    succeeds('build', env: { 'REAL_LANGUAGE' => '1' })
    assert File.executable?(File.join(@repo, 'target/release/member'))
    checkpoint
    add_remote
    succeeds('bump', env: { 'REAL_LANGUAGE' => '1' })
    assert_equal '1.2.4', current_version
    assert_match(/version = "1.2.4"/, File.read(File.join(@repo, 'Cargo.lock')))
  end

  def test_artifacts_and_version_auxiliaries_cannot_escape_repository
    setting('TARGET_DIR', @tmp.inspect)
    assert_match(/inside repository/, fails('build'))
    setting('TARGET_DIR', "'target'")
    File.symlink(@tmp, File.join(@repo, 'target'))
    assert_match(/symlink/, fails('build'))
    FileUtils.rm(File.join(@repo, 'target'))
    external = File.join(@tmp, 'external-version')
    File.write(external, 'unchanged')
    File.symlink(external, File.join(@repo, 'VERSION'))
    checkpoint
    add_remote
    assert_match(/symlink/, fails('bump'))
    assert_equal 'unchanged', File.read(external)
    refute(trace.any? { |row| row[1] == 'push' })
  end

  def test_failed_lock_update_stops_checks_and_milestone_failure_stops_publish
    setting('BENCHMARK', "[#{RbConfig.ruby.inspect}, '-e', 'exit 1'].freeze")
    write('.bump_state.json', JSON.generate(count: 4))
    checkpoint
    add_remote
    fails('bump', env: { 'FAIL' => 'cargo:check' })
    refute(trace.any? { |row| row.first == 'cargo-audit' })
    reset_trace
    fails('bump', '--resume')
    assert_equal 5, JSON.parse(File.read(File.join(@repo, '.bump_state.json'))).fetch('count')
    refute(trace.any? { |row| row[1] == 'push' })
    setting('BENCHMARK', 'nil')
    succeeds('bump', '--resume')
    assert_equal '1.2.4', current_version
  end

  def test_twentieth_milestone_and_invalid_state
    write('.bump_state.json', JSON.generate(count: 'bad'))
    checkpoint
    add_remote
    assert_match(/invalid bump count/, fails('bump'))
    assert_equal '1.2.3', current_version
    setting('DEEP_TEST', "[#{RbConfig.ruby.inspect}, '-e', 'exit 1'].freeze")
    write('.bump_state.json', JSON.generate(count: 19))
    checkpoint
    fails('bump')
    assert_equal 20, JSON.parse(File.read(File.join(@repo, '.bump_state.json'))).fetch('count')
    refute(trace.any? { |row| row[1] == 'push' })
  end

  def test_declared_output_must_exist_after_build
    setting('ARTIFACTS', "['target/release/missing'].freeze")
    assert_match(/artifact missing/, fails('build'))
    refute File.exist?(marker)
    assert_match(/only supported/, fails('install', '--link'))
    refute(trace.any? { |row| row[1] == 'push' })
  end
end
