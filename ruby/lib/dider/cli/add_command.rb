# frozen_string_literal: true

require_relative '../importer'
require_relative '../formatter'
require_relative '../shortcut_registry'
require_relative '../config'

module Dider
  class CLI
    class AddCommand
      def run(args)
        if args.empty?
          puts 'Usage: dider add <source_id_or_url>'
          exit 1
        end

        source = args.shift
        shortcuts = ShortcutRegistry.load

        puts "Resolving #{source}..."
        entry = Importer.import(source, shortcuts)

        if entry
          main_bib_path = Config.get('main_bib')
          formatted = Formatter.format_entry(entry)
          if main_bib_path.empty?
            puts 'Warning: main_bib not configured. Outputting to stdout.'
            puts formatted
          else
            # Prepend or append to main_bib
            File.open(File.expand_path(main_bib_path), 'a') do |f|
              f.puts "\n#{formatted}"
            end
            puts "Added [#{entry.key}] to #{main_bib_path}"
          end
        else
          puts 'Failed to resolve source.'
          exit 1
        end
      end
    end
  end
end
