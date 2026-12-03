# frozen_string_literal: true

require 'bibtex'
require_relative '../latex_parser'
require_relative '../config'

module Dider
  class CLI
    class CheckCitationsCommand
      def run(args)
        if args.empty?
          puts 'Usage: dider check-citations <file.tex> [--bib local.bib]'
          exit 1
        end

        tex_path = args.shift

        bib_path = Config.get('main_bib')
        if args.include?('--bib')
          idx = args.index('--bib')
          bib_path = args[idx + 1]
        end

        if bib_path.nil? || bib_path.empty?
          puts 'Error: No bibliography configured or provided.'
          exit 1
        end

        keys = LatexParser.extract_keys(tex_path)
        bib = BibTeX.open(File.expand_path(bib_path))

        missing = []
        keys.each do |key|
          missing << key unless bib[key.to_sym]
        end

        if missing.any?
          puts "Found #{missing.size} missing citations:"
          missing.each { |m| puts "  - #{m}" }
          exit 1
        else
          puts "All #{keys.size} citations are present in the bibliography."
        end
      end
    end
  end
end
