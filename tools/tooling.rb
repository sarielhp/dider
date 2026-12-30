# frozen_string_literal: true

require 'date'
require 'digest'
require 'etc'
require 'fileutils'
require 'json'
require 'open3'
require 'securerandom'
require_relative 'settings'
require_relative 'language'

# Copy beside the entry points. This helper never loads the live standards checkout.
module Tooling
  SEMVER = /\A(0|[1-9]\d*)\.(0|[1-9]\d*)\.(0|[1-9]\d*)\z/

  HELP_FLAGS = %w[-h --help].freeze

  module_function

  def setup
    Dir.chdir(File.realpath(File.expand_path('..', __dir__)))
    ENV['PATH'] = search_paths.join(File::PATH_SEPARATOR)
    Language.setup
  end

  def search_paths
    (ENV.fetch('PATH', '').split(File::PATH_SEPARATOR) + Language.tool_paths).uniq
  end

  def find_tool(name)
    return ToolSettings::TOOLS.fetch(name) if ToolSettings::TOOLS.key?(name)

    search_paths.map { |dir| File.join(dir, name) }.find { |path| File.file?(path) && File.executable?(path) }
  end

  def executable(name)
    path = find_tool(name)
    raise "required tool missing: #{name}; bootstrap separately with authorization" unless path &&
                                                                                           File.file?(path) && File.executable?(path)

    File.expand_path(path)
  end

  def capture(*args)
    Open3.capture3([args.first, args.first], *args.drop(1))
  rescue SystemCallError => e
    raise "cannot execute #{args.first}: #{e.message}"
  end

  def run(*args)
    started = monotonic_time
    puts "+ #{args.join(' ')}"
    $stdout.flush
    check_deadline
    pid = Process.spawn([args.first, args.first], *args.drop(1), pgroup: !@deadline.nil?)
    status = wait_command(pid)
    puts format('  Finished in %.2fs', monotonic_time - started)
    raise "command failed (#{status.exitstatus || status.termsig}): #{args.inspect}" unless status.success?

    status
  rescue SystemCallError => e
    raise "cannot execute #{args.first}: #{e.message}"
  ensure
    terminate_command(pid) if @deadline && pid && !status
  end

  def monotonic_time
    Process.clock_gettime(Process::CLOCK_MONOTONIC)
  end

  def check_deadline
    return unless @deadline && monotonic_time >= @deadline

    raise "Medium gate exceeded its #{ToolSettings::MEDIUM_BUDGET}-second budget; " \
          'run tools/gate --full for cold builds or slower checks'
  end

  def wait_command(pid)
    return Process.wait2(pid).last unless @deadline

    loop do
      result = Process.wait2(pid, Process::WNOHANG)
      return result.last if result

      if monotonic_time >= @deadline
        terminate_command(pid)
        check_deadline
      end
      sleep 0.01
    end
  end

  def terminate_command(pid)
    begin
      Process.kill('KILL', -pid)
    rescue Errno::ESRCH
      # The process group may have exited between the timeout and the signal.
    end
    Process.wait(pid)
  rescue Errno::ECHILD
    # Already reaped after a timeout.
  end

  def git(*args)
    out, err, status = capture(executable('git'), *args)
    raise "git #{args.first} failed: #{out}#{err}" unless status.success?

    out
  end

  def query(*args)
    out, err, status = capture(*args)
    raise "query failed: #{args.inspect}\n#{out}#{err}" unless status.success?

    out
  end

  def script(name, *)
    path = File.join(Dir.pwd, 'tools', name)
    raise "required entry point missing or not executable: tools/#{name}" unless File.file?(path) && File.executable?(path)

    run(path, *)
  end

  def contained_path(path)
    root = Dir.pwd
    target = File.expand_path(path)
    raise "path must stay inside repository: #{path}" unless target.start_with?("#{root}/")

    ancestor = target
    ancestor = File.dirname(ancestor) until File.exist?(ancestor) || File.symlink?(ancestor)
    resolved = File.realpath(ancestor)
    raise "symlink escapes repository: #{path}" unless resolved == root || resolved.start_with?("#{root}/")
    raise "path cannot target Git metadata: #{path}" if target == File.join(root, '.git') || target.start_with?("#{root}/.git/")
    raise "target cannot be a symlink: #{path}" if File.symlink?(target)

    target
  end

  def state_path(name)
    git('rev-parse', '--git-path', "tooling-#{name}.json").strip
  end

  def head
    git('rev-parse', 'HEAD').strip
  end

  def file_input(path)
    return "#{path}\0missing\0" unless File.exist?(path)

    resolved = File.symlink?(path) ? File.realpath(path) : path
    "#{path}\0#{resolved}\0#{File.binread(path)}\0#{File.stat(path).mode & 0o777}\0"
  end

  def input_digest
    files = git('ls-files', '-c', '-o', '--exclude-standard', '-z').split("\0")
    files.select! { |path| File.exist?(path) || File.symlink?(path) }
    files.concat(Dir.glob('tools/**/*', File::FNM_DOTMATCH).select { |path| File.file?(path) })
    files.concat(Language.required_inputs)
    files.concat(ToolSettings::VERIFICATION_INPUTS.flat_map { |pattern| Dir.glob(pattern, File::FNM_DOTMATCH) })
    digest = Digest::SHA256.new
    files.uniq.sort.each { |path| digest << file_input(path) }
    tools = Language.verification_tools.map do |name|
      path = find_tool(name)
      [name, path, path && File.file?(path) ? Digest::SHA256.file(path).hexdigest : nil]
    end
    digest << JSON.generate([tools, Language.environment])
    digest.hexdigest
  end

  def record(level)
    File.write(state_path('verification'), JSON.generate(head: head, level: level, inputs: input_digest))
  end

  def verified?(full)
    path = state_path('verification')
    return false unless File.file?(path)

    data = JSON.parse(File.read(path), symbolize_names: true)
    return false unless data.is_a?(Hash)

    levels = full ? ['full'] : %w[medium full]
    data[:head] == head && levels.include?(data[:level]) && data[:inputs] == input_digest
  rescue JSON::ParserError
    false
  end

  def gate(level)
    raise "unknown gate tier: #{level}" unless %w[fast medium full].include?(level)

    started = monotonic_time
    @deadline = started + ToolSettings::MEDIUM_BUDGET if level == 'medium'
    Language.preflight(level)
    checked = input_digest
    Language.fast_checks
    ToolSettings::FAST_CHECKS.each { |args| run(*args) }
    unless level == 'fast'
      Language.medium_checks
      ToolSettings::MEDIUM_CHECKS.each { |args| run(*args) }
    end
    if level == 'full'
      script('test')
      Language.deep_review
      ToolSettings::FULL_CHECKS.each { |args| run(*args) }
      Language.gate_finish
    end
    raise 'gate changed source or verification inputs; inspect and rerun' unless checked == input_digest

    check_deadline
    puts format('%<tier>s gate passed in %<seconds>.2fs', tier: level.capitalize, seconds: monotonic_time - started)
  ensure
    @deadline = nil
  end

  def commit(message, full)
    script('gate', full ? '--full' : '--medium') unless verified?(full)
    checked = input_digest
    git('add', '-A')
    git('commit', '-m', message)
    unless checked == input_digest && git('status', '--porcelain').empty?
      raise 'commit hook changed checked inputs or committed tree; inspect and recheck'
    end

    record(full ? 'full' : 'medium')
    puts "Committed locally: #{message}"
  end

  def upstream
    branch = git('symbolic-ref', '--short', 'HEAD').strip
    remote = git('config', '--get', "branch.#{branch}.remote").strip
    ref = git('config', '--get', "branch.#{branch}.merge").strip
    raise 'release requires a remote branch upstream' if remote.empty? || remote == '.' || !ref.start_with?('refs/heads/')

    git('check-ref-format', ref)
    destinations = git('remote', 'get-url', '--push', '--all', remote).lines.map(&:strip)
    raise 'release requires one upstream push destination' unless destinations.length == 1

    [destinations.first, ref]
  end

  def version
    path, value = Language.version
    contained_path(path)
    raise "invalid semantic version: #{value.inspect}" unless SEMVER.match?(value)

    [path, value]
  end

  def next_version(current, level)
    parts = current.split('.').map(&:to_i)
    index = %w[major minor patch].index(level)
    raise "unsupported bump level: #{level}" unless index

    parts[index] += 1
    ((index + 1)..2).each { |position| parts[position] = 0 }
    parts.join('.')
  end

  def release_tag_absent(tag, destination)
    _, err, status = capture(executable('git'), 'show-ref', '--verify', '--quiet', "refs/tags/#{tag}")
    raise "cannot check local release tag: #{err}" unless [0, 1].include?(status.exitstatus)
    raise "release tag already exists locally: #{tag}" if status.success?
    raise "release tag already exists remotely: #{tag}" unless git('ls-remote', destination, "refs/tags/#{tag}").empty?
  end

  def bump(level = 'patch')
    if File.exist?(state_path('release'))
      raise 'unfinished release; inspect local state and use tools/bump --resume, or --abandon if nothing was published'
    end

    destination, ref = upstream
    _, current = version
    raise 'bump requires a clean working tree' unless git('status', '--porcelain').empty?

    updated = next_version(current, level)
    tag = ToolSettings::RELEASE_TAG ? "v#{updated}" : nil
    release_tag_absent(tag, destination) if tag
    data = { base: head, version: updated, destination: destination, ref: ref, tag: tag }
    data[:milestone] = Language.next_milestone
    File.write(state_path('release'), JSON.generate(data))
    Language.update_version(updated)
    ToolSettings::VERSION_UPDATE.each { |args| run(*args) }
    Language.synchronize_version
    Language.prepare_milestone(data.fetch(:milestone))
    finish_pending_commit(data)
    publish(data)
  rescue StandardError => e
    raise "#{e.message}\nLocal state retained. Inspect and use tools/bump --resume; it never bumps again. " \
          'If nothing was published, tools/bump --abandon drops it.'
  end

  def finish_pending_commit(data)
    raise 'HEAD changed before pending release commit' unless head == data.fetch(:base)
    raise 'pending version changed; inspect local files' unless version.last == data.fetch(:version)

    checked = input_digest
    script('gate', '--full')
    Language.milestone_checks(data.fetch(:milestone))
    raise 'milestone checks changed source or checked inputs; inspect and rerun' unless checked == input_digest

    git('add', '-A')
    git('commit', '-m', "chore: bump version to #{data.fetch(:version)}")
    unless checked == input_digest && git('status', '--porcelain').empty?
      raise 'commit hook changed checked release inputs or committed tree; inspect and recheck'
    end

    data[:commit] = head
    data[:inputs] = input_digest
    File.write(state_path('release'), JSON.generate(data))
  end

  def resume
    path = state_path('release')
    raise 'no interrupted release to resume' unless File.file?(path)

    data = JSON.parse(File.read(path), symbolize_names: true)
    unless data[:commit]
      unless head == data.fetch(:base) && version.last == data.fetch(:version)
        raise 'HEAD or version changed; inspect, then drop the pending release with tools/bump --abandon'
      end

      ToolSettings::VERSION_UPDATE.each { |args| run(*args) }
      Language.synchronize_version
      Language.prepare_milestone(data.fetch(:milestone))
      finish_pending_commit(data)
    end
    unchanged = head == data.fetch(:commit) && git('status', '--porcelain').empty? && input_digest == data.fetch(:inputs)
    raise 'HEAD, working tree, or checked inputs changed since release commit' unless unchanged

    publish(data)
  end

  # Drops a pending release that never reached the remote, so a bump that can
  # no longer resume (HEAD moved, the fix needed a commit) does not need its
  # state file deleted by hand. The bump commit and its local tag go only while
  # HEAD is still that commit; an uncommitted pending version is restored.
  # Other files the bump touched are listed, not reverted.
  def abandon
    path = state_path('release')
    raise 'no interrupted release to abandon' unless File.file?(path)

    data = JSON.parse(File.read(path), symbolize_names: true)
    refuse_published_release(data)
    data[:commit] ? drop_release_commit(data) : restore_pending_version(data)
    FileUtils.rm_f(path)
    puts "Abandoned release #{data.fetch(:version)}; nothing was published"
    left = git('status', '--porcelain')
    puts "Left for inspection:\n#{left}" unless left.empty?
  end

  def refuse_published_release(data)
    destination = data.fetch(:destination)
    published = data[:commit] && git('ls-remote', destination, data.fetch(:ref)).split.first == data[:commit]
    published ||= data[:tag] && !git('ls-remote', destination, "refs/tags/#{data[:tag]}").empty?
    raise 'the release already reached the remote; finish it with tools/bump --resume' if published
  end

  def drop_release_commit(data)
    commit = data.fetch(:commit)
    raise 'HEAD is no longer the release commit; inspect and remove it by hand' unless head == commit
    raise 'abandon requires a clean working tree' unless git('status', '--porcelain').empty?

    delete_release_tag(data[:tag], commit) if data[:tag]
    git('reset', '--keep', "#{commit}^")
  end

  def delete_release_tag(tag, commit)
    ref = "refs/tags/#{tag}"
    _, _, status = capture(executable('git'), 'show-ref', '--verify', '--quiet', ref)
    git('tag', '-d', tag) if status.success? && git('rev-parse', "#{ref}^{}").strip == commit
  end

  def restore_pending_version(data)
    file, value = version
    git('checkout', 'HEAD', '--', file) if value == data.fetch(:version)
  end

  def ensure_release_tag(data)
    return unless data[:tag]

    ref = "refs/tags/#{data.fetch(:tag)}"
    _, err, status = capture(executable('git'), 'show-ref', '--verify', '--quiet', ref)
    raise "cannot check release tag: #{err}" unless [0, 1].include?(status.exitstatus)

    unless status.success?
      git('tag', '-a', data.fetch(:tag), data.fetch(:commit), '-m', "Release #{data.fetch(:version)}")
      return
    end
    raise 'existing release tag points to another commit' unless git('rev-parse', "#{ref}^{}").strip == data.fetch(:commit)
  end

  def publish(data)
    ensure_release_tag(data)
    refs = ["#{data.fetch(:commit)}:#{data.fetch(:ref)}"]
    refs << "refs/tags/#{data[:tag]}:refs/tags/#{data[:tag]}" if data[:tag]
    git('push', '--atomic', data.fetch(:destination), *refs)
    actual = git('ls-remote', '--exit-code', data.fetch(:destination), data.fetch(:ref)).split.first
    raise "remote branch mismatch: #{actual.inspect}" unless actual == data.fetch(:commit)

    if data[:tag]
      actual = git('ls-remote', '--exit-code', data.fetch(:destination), "refs/tags/#{data[:tag]}^{}").split.first
      raise "remote tag mismatch: #{actual.inspect}" unless actual == data.fetch(:commit)
    end
    FileUtils.rm_f(state_path('verification'))
    FileUtils.rm_f(state_path('release'))
    puts "Released #{data.fetch(:version)}: branch and requested tag pushed and verified"
  end

  def install(link: false, names: [])
    raise 'link installation is only supported for interpreted Ruby artifacts' if link && Language.name != 'Ruby'

    targets = ToolSettings::INSTALL_TARGETS
    raise 'installation unsupported: declare INSTALL_TARGETS' if targets.empty?

    selected = names.empty? ? targets : targets.select { |source, _| names.include?(File.basename(source)) }
    missing = names - selected.keys.map { |source| File.basename(source) }
    raise "undeclared installation names: #{missing.inspect}" unless missing.empty?

    selected.each do |source, destination|
      contained_path(source)
      raise "installation source is not declared: #{source}" unless Language.artifacts.include?(source)
      raise "installation target must be absolute: #{destination}" unless destination.start_with?('/')
      raise "installation target is a directory: #{destination}" if File.directory?(destination)

      next unless File.symlink?(destination)

      valid_link = (link && File.realpath(destination) == File.expand_path(source)) ||
                   (!link && arch_symlink?(destination) && bin_installer_for(destination))
      raise "installation target is an unrelated symlink: #{destination}" unless valid_link
    end
    script('build')
    selected.each { |source, destination| install_artifact(source, destination, link) }
    puts 'Installation verified'
  end

  def install_artifact(source, destination, link)
    built = contained_path(source)
    raise "installation source is not executable: #{source}" unless File.file?(built) && File.executable?(built)

    expected = Digest::SHA256.file(built).hexdigest
    FileUtils.mkdir_p(File.dirname(destination))
    if link
      FileUtils.rm_f(destination)
      FileUtils.ln_s(built, destination)
      raise "installed link mismatch: #{destination}" unless File.realpath(destination) == built
    end
    install_copy(built, destination) unless link
    actual = link ? destination : arch_installed_path(destination)
    raise "installed artifact mismatch: #{destination}" unless expected == Digest::SHA256.file(actual).hexdigest

    mode_ok = actual == destination ? File.stat(built).mode == File.stat(actual).mode : File.executable?(actual)
    raise "installed permissions mismatch: #{destination}" unless mode_ok
  end

  def install_copy(built, destination)
    installer = bin_installer_for(destination)
    if installer
      ok = system(installer, '--dir', File.dirname(destination), '--name', File.basename(destination), built)
      raise "install_bin failed: #{destination}" unless ok

      return
    end

    dir = File.dirname(destination)
    staging = File.join(dir, ".#{File.basename(destination)}.install.#{Process.pid}.#{SecureRandom.hex(6)}")
    FileUtils.cp(built, staging, preserve: true)
    File.rename(staging, destination)
  ensure
    FileUtils.rm_f(staging) if staging && File.exist?(staging)
  end

  def bin_installer_for(destination)
    installer = File.expand_path('~/bin/install_bin')
    dispatcher = File.join(File.dirname(destination), '_arch_exec')
    return installer if File.executable?(installer) && File.exist?(dispatcher)

    nil
  end

  def arch_symlink?(destination)
    File.symlink?(destination) && File.readlink(destination) == '_arch_exec'
  end

  def arch_installed_path(destination)
    return destination unless arch_symlink?(destination)

    uname = Etc.uname
    platform = "#{uname[:sysname].downcase}-#{uname[:machine]}"
    File.join(File.dirname(destination), 'arch', platform, File.basename(destination))
  end

  def release(message, install_requested)
    published = false
    upstream
    version
    script('commit', message)
    script('bump')
    published = true
    script('install') if install_requested
  rescue StandardError => e
    state = if published
              'Release published and verified; installation failed. Retry tools/install separately.'
            else
              'Release failed before verified publication; inspect pending/local state before resuming.'
            end
    raise "#{e.message}\n#{state}"
  end

  # A script's help is printed, and nothing else happens, whenever -h or
  # --help is among its arguments. The scripts took any lone argument as their
  # commit message, so `tools/release --help` committed pending work as
  # "--help", bumped the version and published the release.
  def entry(help = nil)
    if ARGV.intersect?(HELP_FLAGS)
      puts help || "#{File.basename($PROGRAM_NAME)}: no help written for this script"
      exit
    end
    setup
    yield
  rescue StandardError => e
    abort e.message
  end

  # A commit message is what the commit is called for good once it is pushed,
  # so one that looks like an option -- a mistyped --ful, a --dry-run the
  # script does not have -- is refused rather than committed.
  def commit_message(text)
    raise 'the commit message is empty' if text.strip.empty?
    raise "refusing a commit message that looks like an option: #{text}" if text.start_with?('-')

    text
  end
end
