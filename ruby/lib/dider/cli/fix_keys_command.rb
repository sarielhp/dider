# frozen_string_literal: true

module Dider
  class CLI
    class FixKeysCommand
      def run(args)
        if args.empty?
          puts 'Usage: dider fix-keys <file.tex>'
          exit 1
        end

        tex_path = args.shift
        fix_log_path = '.fix_bibliography'

        unless File.exist?(fix_log_path)
          puts "Error: #{fix_log_path} not found. Run format-keys first."
          exit 1
        end

        fixes = {}
        File.readlines(fix_log_path).each do |line|
          old_key, new_key = line.strip.split(' -> ')
          fixes[old_key] = new_key if old_key && new_key
        end

        if fixes.empty?
          puts 'No fixes to apply.'
          exit 0
        end

        content = File.read(tex_path)
        fixes.each do |old_key, new_key|
          # Only replace exactly matching keys inside \cite{} lists
          # This is a naive regex replacement; ideally we'd use a LaTeX parser
          content.gsub!(/(\\cite[a-zA-Z*]*\s*(?:\[[^\]]*\])?\s*\{)([^}]*)#{Regexp.escape(old_key)}([^}]*\})/) do |match|
            ::Regexp.last_match(1)
            list = ::Regexp.last_match(2)
            ::Regexp.last_match(3)
            list_split = list.split(',')
            match.sub!(old_key, new_key) if list_split.include?(old_key) || list_split.map(&:strip).include?(old_key)
            match
          end
        end

        File.write(tex_path, content)
        puts "Updated keys in #{tex_path}."
      end
    end
  end
end
