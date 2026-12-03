# frozen_string_literal: true

require 'bibtex'
require 'tty-table'
require_relative '../config'

module Dider
  class CLI
    class StatsCommand
      def run(_args)
        main_bib_path = Config.get('main_bib')

        if main_bib_path.nil? || main_bib_path.empty?
          puts 'Error: main_bib not configured.'
          exit 1
        end

        bib = BibTeX.open(File.expand_path(main_bib_path))

        entries = bib.data.grep(BibTeX::Entry)
        total = entries.size
        types = Hash.new(0)
        has_doi = 0
        has_url = 0

        entries.each do |entry|
          types[entry.type] += 1
          has_doi += 1 if entry.has_field?(:doi)
          has_url += 1 if entry.has_field?(:url)
        end

        puts "Bibliography Stats: #{File.basename(main_bib_path)}"
        puts "Total Entries: #{total}"
        puts "DOI Coverage: #{(has_doi.to_f / total * 100).round(1)}% (#{has_doi}/#{total})"
        puts "URL Coverage: #{(has_url.to_f / total * 100).round(1)}% (#{has_url}/#{total})"

        puts "\nTypes:"
        table = TTY::Table.new(%w[Type Count], types.to_a.sort_by { |_, v| -v })
        puts table.render(:unicode)
      end
    end
  end
end
