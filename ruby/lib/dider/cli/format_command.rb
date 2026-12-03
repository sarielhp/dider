# frozen_string_literal: true

require 'bibtex'
require 'optparse'
require_relative '../formatter'
require_relative '../normalizer'
require_relative '../shortcut_registry'

module Dider
  class CLI
    class FormatCommand
      def run(args)
        options = parse_options(args)
        file_path = args.shift

        if file_path.nil?
          puts 'Usage: dider format <file.bib> [--inplace] [-o output.bib]'
          exit 1
        end

        bib = BibTeX.open(file_path)
        shortcuts = ShortcutRegistry.load

        # Optional normalization
        bib.data.grep(BibTeX::Entry).each do |entry|
          Normalizer.normalize(entry, shortcuts)
        end

        formatted_output = Formatter.format(bib)
        save_or_print(formatted_output, file_path, options)
      end

      private

      def parse_options(args)
        options = {}
        parser = OptionParser.new do |opts|
          opts.banner = 'Usage: dider format <file.bib> [options]'
          opts.on('-i', '--inplace', 'Format file in place') { options[:inplace] = true }
          opts.on('-o', '--output FILE', 'Write output to file') { |f| options[:output] = f }
        end
        parser.parse!(args)
        options
      end

      def save_or_print(content, file_path, options)
        if options[:inplace]
          File.write(file_path, content)
          puts "Formatted #{file_path} in place."
        elsif options[:output]
          File.write(options[:output], content)
          puts "Saved formatted bibliography to #{options[:output]}."
        else
          puts content
        end
      end
    end
  end
end
