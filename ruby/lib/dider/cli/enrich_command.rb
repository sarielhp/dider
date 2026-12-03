# frozen_string_literal: true

require 'optparse'
require 'bibtex'
require_relative '../enricher'
require_relative '../formatter'
require_relative '../shortcut_registry'

module Dider
  class CLI
    class EnrichCommand
      def run(args)
        options, files = parse_args(args)
        if files.empty?
          puts 'Usage: dider enrich <file.bib> [options]'
          puts 'Run with --help for available options.'
          exit 1
        end

        files.each { |file| process_file(file, options) }
      end

      private

      def parse_args(args)
        options = default_options
        parser = OptionParser.new do |opts|
          configure_options(opts, options)
        end
        files = parser.parse(args)
        [options, files]
      end

      def default_options
        {
          inplace: false,
          output: nil,
          threads: 5,
          sources: Enricher::DEFAULT_SOURCES,
          overwrite: false,
          min_score: 0.82,
          web_search: Config.web_search_enabled?,
          ai: Config.ai_enabled?
        }
      end

      def configure_options(opts, options)
        opts.banner = 'Usage: dider enrich <file.bib> [options]'
        opts.on('-i', '--inplace', 'Modify file in place') { options[:inplace] = true }
        opts.on('-o', '--output FILE', 'Write output to file') { |v| options[:output] = v }
        opts.on('-t', '--threads N', Integer, 'Worker threads (default: 5)') { |v| options[:threads] = v }
        opts.on('-s', '--sources LIST', 'Sources: dblp,crossref,arxiv,openalex') do |v|
          options[:sources] = v.split(',').map(&:strip)
        end
        opts.on('-f', '--overwrite', 'Overwrite existing fields') { options[:overwrite] = true }
        opts.on('--min-score SCORE', Float, 'Minimum match score (default: 0.82)') { |v| options[:min_score] = v }
        opts.on('--[no-]web-search', 'Enable or disable Tier 2 Web Search') { |v| options[:web_search] = v }
        opts.on('--[no-]ai', 'Enable or disable Tier 3 AI reasoning') { |v| options[:ai] = v }
        opts.on('--tiers LIST', 'Active tiers, e.g. 1, 1,2, or 1,2,3') do |v|
          tiers = v.split(',').map(&:to_i)
          options[:web_search] = tiers.include?(2)
          options[:ai] = tiers.include?(3)
        end
      end

      def process_file(file_path, options)
        tiers_str = ['1:APIs', options[:web_search] ? '2:Web' : nil, options[:ai] ? '3:AI' : nil].compact.join('+')
        puts "Enriching #{file_path} using [#{tiers_str}] (#{options[:threads]} threads)..."
        bib = BibTeX.open(file_path)
        shortcuts = ShortcutRegistry.load

        enriched_bib = Enricher.enrich(
          bib,
          shortcuts,
          sources: options[:sources],
          threads: options[:threads],
          overwrite: options[:overwrite],
          min_score: options[:min_score],
          web_search: options[:web_search],
          ai: options[:ai]
        )

        save_output(enriched_bib, file_path, options)
      end

      def save_output(bib, file_path, options)
        content = Formatter.format(bib)
        if options[:inplace]
          File.write(file_path, content)
          puts "Saved enriched bibliography in place to #{file_path}."
        elsif options[:output]
          File.write(options[:output], content)
          puts "Saved enriched bibliography to #{options[:output]}."
        else
          puts content
        end
      end
    end
  end
end
