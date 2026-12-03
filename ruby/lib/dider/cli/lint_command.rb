# frozen_string_literal: true

require 'bibtex'
require_relative '../linter'
require_relative '../shortcut_registry'

module Dider
  class CLI
    class LintCommand
      def run(args)
        if args.empty?
          puts 'Usage: dider lint <file.bib>'
          exit 1
        end

        file_path = args.shift
        bib = BibTeX.open(file_path)
        shortcuts = ShortcutRegistry.load

        results = Linter.lint(bib, shortcuts)

        if results[:errors].empty? && results[:warnings].empty?
          puts 'No issues found.'
        else
          results[:errors].each { |e| puts "[ERROR] #{e}" }
          results[:warnings].each { |w| puts "[WARN]  #{w}" }
          exit 1 if results[:errors].any?
        end
      end
    end
  end
end
