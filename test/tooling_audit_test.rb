# frozen_string_literal: true

require 'minitest/autorun'
require 'open3'
require 'tmpdir'

class ToolingAuditTest < Minitest::Test
  AUDITOR = File.expand_path('../tools/rust-audit', __dir__)

  def audit(source)
    Dir.mktmpdir('dider-audit-') do |directory|
      File.write(File.join(directory, 'sample.rs'), source)
      return Open3.capture3(AUDITOR, '--strict', '--quiet', directory)
    end
  end

  def test_rejects_undocumented_unsafe_and_production_unwrap
    out, _, status = audit("fn read_input() {\n    let value = input.parse().unwrap();\n    unsafe { execute(); }\n}\n")
    refute status.success?
    assert_includes out, 'production unwrap/expect without // INVARIANT:'
    assert_includes out, 'bare unsafe without // SAFETY:'
  end

  def test_rejects_excessive_nesting
    source = "fn nested() {\n" + ("    if ready {\n" * 5) + ("    }\n" * 5) + "}\n"
    out, _, status = audit(source)
    refute status.success?
    assert_includes out, 'depth 5 (limit 4)'
  end

  def test_test_module_unwraps_do_not_disable_production_checks
    source = <<~RUST
      #[cfg(test)]
      mod tests {
          fn test_parse() {
              let value = input.parse().unwrap();
          }
      }
      fn parse_input() {
          let value = input.parse().unwrap();
      }
    RUST
    out, _, status = audit(source)
    refute status.success?
    assert_includes out, 'parse_input()'
    refute_includes out, 'test_parse()'
  end
end
