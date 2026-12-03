# frozen_string_literal: true

require 'bibtex'
require 'colorize'
require_relative '../config'

module Dider
  class CLI
    class FindCommand
      def run(args)
        if args.empty?
          puts 'Usage: dider find <query>'
          exit 1
        end

        query = args.join(' ').downcase
        main_bib_path = Config.get('main_bib')

        if main_bib_path.nil? || main_bib_path.empty?
          puts 'Error: main_bib not configured.'
          exit 1
        end

        bib = BibTeX.open(File.expand_path(main_bib_path))

        results = bib.data.grep(BibTeX::Entry).select do |entry|
          match?(entry, query)
        end

        if results.empty?
          puts 'No matches found.'
        else
          puts "Found #{results.size} matches:\n\n"
          results.each do |entry|
            display_entry(entry)
          end
        end
      end

      private

      def match?(entry, query)
        key_match = entry.key.to_s.downcase.include?(query)
        author_match = entry.has_field?(:author) && entry.author.to_s.downcase.include?(query)
        title_match = entry.has_field?(:title) && entry.title.to_s.downcase.include?(query)

        key_match || author_match || title_match
      end

      def display_entry(entry)
        puts "[#{entry.key.to_s.green}]"
        puts "  Author: #{entry.author.to_s.yellow}" if entry.has_field?(:author)
        puts "  Title:  #{entry.title.to_s.cyan}" if entry.has_field?(:title)
        puts "  Year:   #{entry.year}" if entry.has_field?(:year)
        puts ''
      end
    end
  end
end
