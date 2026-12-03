# frozen_string_literal: true

# Repository-local scanner adapted from the Rust standards auditor.
class RustFunctionScanner
  def initialize(lines, file_is_test, options)
    @lines = lines
    @file_is_test = file_is_test
    @options = options
    @functions = []
    @function = nil
    @attributes = []
    @file_depth = 0
    @test_depth = nil
    @in_block_comment = false
  end

  def scan
    @lines.each_with_index { |line, index| consume_line(line, index) }
    @functions
  end

  private

  def consume_line(line, index)
    raw = line.strip
    test_attribute = @attributes.any? { |attribute| attribute.include?('cfg(test)') }
    @test_depth = @file_depth if raw.match?(/mod\s+tests\b/) || (test_attribute && raw.match?(/mod\s+\w+/))
    if raw.start_with?('#[')
      @attributes << raw
      return
    end
    return if raw.empty? || raw.start_with?('//')

    open_function(line, index) unless @function
    @attributes = [] unless @function
    clean, @in_block_comment = clean_code_line(line, @in_block_comment)
    @file_depth += clean.count('{') - clean.count('}')
    @test_depth = nil if @test_depth && @file_depth <= @test_depth
    return unless @function

    update_function_depth(clean)
    close_function(index) if @function[:brace_depth] <= 0 && clean.include?('}')
  end

  def open_function(line, index)
    pattern = /^\s*(?:pub(?:\([^)]+\))?\s+)?(?:async\s+)?(?:unsafe\s+)?(?:extern(?:\s+"[^"]+")?\s+)?fn\s+([A-Za-z0-9_]+)/
    match = line.match(pattern)
    return unless match

    name = match[1]
    is_test = @file_is_test || !@test_depth.nil? || name.start_with?('test_') || name.end_with?('_test') ||
              @attributes.any? { |attribute| attribute.include?('test') }
    @function = { name: name, start: index, is_test: is_test, brace_depth: 0, control_depth: 0, max_depth: 0 }
    @attributes = []
  end

  def update_function_depth(clean)
    if clean.match?(/\b(?:if|for|while|loop|match)\b/) && clean.include?('{') && !clean.match?(/\blet\b.*=\s*.*else\s*\{/)
      @function[:control_depth] += 1
      @function[:max_depth] = [@function[:max_depth], @function[:control_depth]].max
    end
    if clean.include?('}') && @function[:control_depth].positive? && !clean.match?(/fn\s+/)
      @function[:control_depth] -= [clean.count('}'), @function[:control_depth]].min
    end
    @function[:brace_depth] += clean.count('{') - clean.count('}')
  end

  def limits
    name = @function[:name]
    dispatcher = name.start_with?('handle', 'dispatch', 'match_', 'route')
    builder = name.start_with?('build', 'render', 'init', 'generate', 'cli', 'args')
    line_limit = if @function[:is_test] && !@options[:include_tests]
                   @options[:test_func_max]
                 elsif dispatcher && @function[:max_depth] <= 2
                   @options[:dispatcher_max]
                 elsif builder && @function[:max_depth] <= 3
                   @options[:builder_max]
                 else
                   @options[:max_func]
                 end
    branch_limit = builder || dispatcher ? @options[:builder_branches] : @options[:max_branches]
    [line_limit, branch_limit]
  end

  def close_function(index)
    lines = @lines[@function[:start]..index]
    branches = count_branches(lines)
    depth = @function[:max_depth]
    line_limit, branch_limit = limits
    issues = []
    issues << "#{lines.length} lines (limit #{line_limit})" if lines.length > line_limit
    issues << "depth #{depth} (limit #{@options[:max_depth]})" if depth > @options[:max_depth]
    if (!@function[:is_test] || @options[:include_tests]) && branches > branch_limit
      issues << "#{branches} branches (limit #{branch_limit})"
    end
    issues.concat(check_style_issues(lines, @function[:is_test], @options[:check_unwraps]))
    unless issues.empty?
      @functions << { name: @function[:name], line: @function[:start] + 1,
                      lines: lines.length, depth: depth, branches: branches, issues: issues }
    end
    @function = nil
  end
end
