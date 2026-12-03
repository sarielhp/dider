# frozen_string_literal: true

require 'bibtex'
require_relative '../latex_parser'
require_relative '../formatter'
require_relative '../config'

module Dider
  class CLI
    class ExtractCommand
      def run(args)
        if args.empty?
          puts 'Usage: dider extract <file.tex> -o <out.bib>'
          exit 1
        end

        tex_path = args.shift

        out_path = 'extracted.bib'
        if args.include?('-o')
          idx = args.index('-o')
          out_path = args[idx + 1]
        end

        main_bib_path = Config.get('main_bib')
        if main_bib_path.nil? || main_bib_path.empty?
          puts 'Error: main_bib not configured.'
          exit 1
        end

        puts "Extracting keys from #{tex_path}..."
        keys = LatexParser.extract_keys(tex_path)

        puts "Found #{keys.size} unique keys. Sourcing from #{main_bib_path}..."
        main_bib = BibTeX.open(File.expand_path(main_bib_path))
        extracted_bib = BibTeX::Bibliography.new

        # In a real implementation we would also extract used @string macros
        keys.each do |key|
          entry = main_bib[key.to_sym]
          if entry
            extracted_bib << entry
          else
            puts "Warning: Key #{key} not found in main bibliography."
          end
        end

        Formatter.write(extracted_bib, out_path)
        count = extracted_bib.data.grep(BibTeX::Entry).size
        puts "Extracted #{count} entries to #{out_path}."
      end
    end
  end
end
