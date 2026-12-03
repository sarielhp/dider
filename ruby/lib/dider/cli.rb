# frozen_string_literal: true

require 'optparse'
require_relative 'config'

module Dider
  class CLI
    COMMAND_MAP = {
      'init' => ['cli/init_command', 'InitCommand'],
      'config' => ['cli/config_command', 'ConfigCommand'],
      'find' => ['cli/find_command', 'FindCommand'],
      'stats' => ['cli/stats_command', 'StatsCommand'],
      'extract' => ['cli/extract_command', 'ExtractCommand'],
      'fix-keys' => ['cli/fix_keys_command', 'FixKeysCommand'],
      'check-citations' => ['cli/check_citations_command', 'CheckCitationsCommand'],
      'add' => ['cli/add_command', 'AddCommand'],
      'enrich' => ['cli/enrich_command', 'EnrichCommand'],
      'merge' => ['cli/merge_command', 'MergeCommand'],
      'format' => ['cli/format_command', 'FormatCommand'],
      'format-keys' => ['cli/format_keys_command', 'FormatKeysCommand'],
      'download' => ['cli/download_command', 'DownloadCommand'],
      'lint' => ['cli/lint_command', 'LintCommand']
    }.freeze

    COMMANDS = COMMAND_MAP.keys.freeze

    def self.start(args)
      new.run(args)
    end

    def run(args)
      command = args.shift
      if command.nil? || %w[-h --help].include?(command)
        print_usage
        exit 0
      elsif %w[-v --version].include?(command)
        puts "dider version #{Dider::VERSION}"
        exit 0
      end

      unless COMMANDS.include?(command)
        puts "Unknown command: #{command}"
        print_usage
        exit 1
      end

      dispatch(command, args)
    end

    private

    def dispatch(command, args)
      entry = COMMAND_MAP[command]
      unless entry
        puts "Command '#{command}' is not yet implemented."
        exit 1
      end

      require_relative entry[0]
      klass = Dider::CLI.const_get(entry[1])
      klass.new.run(args)
    end

    def print_usage
      puts <<~USAGE
        dider <command> [options]

        Commands:
          init            Verify environment and initialize config
          config          Manage configuration settings
          add             Add a single reference (DOI, arXiv, etc.)
          enrich          Enrich metadata using external sources
          merge           Merge a verified .bib into target
          format          Format indentation and field ordering
          format-keys     Standardize citation keys and generate .fix_bibliography
          download        Download PDF files for entries in a bibliography
          fix-keys        Rewrite \\cite{} tags in .tex files
          extract         Extract standalone .bib for a .tex manuscript
          find            Interactive search in bibliography
          check-citations Check LaTeX documents for missing citations
          lint            Diagnostics and validation for .bib
          stats           Show metrics and statistics
      USAGE
    end
  end
end
