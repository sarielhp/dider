# frozen_string_literal: true

require 'bibtex'
require_relative '../merger'
require_relative '../formatter'
require_relative '../config'

module Dider
  class CLI
    class MergeCommand
      def run(args)
        if args.empty?
          puts 'Usage: dider merge <source.bib> [target.bib]'
          exit 1
        end

        source_path = args.shift
        target_path = args.shift || Config.get('main_bib')

        if target_path.nil? || target_path.empty?
          puts 'Error: No target bibliography provided and main_bib not configured.'
          exit 1
        end

        source_bib = BibTeX.open(source_path)
        target_bib = BibTeX.open(File.expand_path(target_path))

        puts "Merging #{source_path} into #{target_path}..."
        merged_bib = Merger.merge(source_bib, target_bib)

        Formatter.write(merged_bib, File.expand_path(target_path))
        puts 'Merge complete.'
      end
    end
  end
end
