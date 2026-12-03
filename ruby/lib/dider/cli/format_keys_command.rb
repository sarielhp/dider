# frozen_string_literal: true

require 'bibtex'
require_relative '../key_generator'
require_relative '../normalizer'
require_relative '../formatter'
require_relative '../shortcut_registry'

module Dider
  class CLI
    class FormatKeysCommand
      def run(args)
        if args.empty?
          puts 'Usage: dider format-keys <file.bib> [--inplace]'
          exit 1
        end

        file_path = args.shift
        inplace = args.delete('--inplace')

        bib = BibTeX.open(file_path)
        shortcuts = ShortcutRegistry.load

        fix_log = []

        entries = bib.data.grep(BibTeX::Entry)
        entries.each do |entry|
          old_key = entry.key.to_s

          # Normalize fields
          Normalizer.normalize(entry, shortcuts)

          # Generate new key
          base_key = KeyGenerator.generate(entry)

          # Handle collisions (simplistic approach for now)
          new_key = base_key
          suffix = 'a'
          while collision?(bib, new_key, entry)
            new_key = "#{base_key}#{suffix}"
            suffix = suffix.next
          end

          if old_key != new_key
            entry.key = new_key
            fix_log << "#{old_key} -> #{new_key}"
          end
        end

        content = Formatter.format(bib)
        if inplace
          File.write(file_path, content)
          puts "Formatted #{file_path} in place."
        else
          puts content
        end

        return unless fix_log.any?

        File.write('.fix_bibliography', "#{fix_log.join("\n")}\n")
        puts "Generated .fix_bibliography with #{fix_log.size} changes."
      end

      private

      def collision?(bib, key, current_entry)
        existing = bib[key.to_sym]
        existing && existing != current_entry
      end
    end
  end
end
