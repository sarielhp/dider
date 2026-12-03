# frozen_string_literal: true

require 'fileutils'
require_relative '../config'

module Dider
  class CLI
    class InitCommand
      def run(_args)
        puts "Initializing dider environment...\n\n"
        check_ruby_gems
        check_system_binaries
        init_config
        puts "\nInitialization complete!"
      end

      private

      def check_ruby_gems
        puts 'Checking Ruby Gems...'
        gems = %w[bibtex-ruby latex-decode fuzzy-string-match tty-prompt tty-table colorize]
        gems.each do |gem_name|
          if gem_installed?(gem_name)
            puts "  [OK] #{gem_name}"
          else
            puts "  [MISSING] #{gem_name} - Install with: gem install #{gem_name}"
          end
        end
        puts ''
      end

      def gem_installed?(gem_name)
        require gem_name.gsub('-', '/')
        true
      rescue LoadError
        false
      end

      def check_system_binaries
        puts 'Checking System Binaries...'
        binaries = %w[bibtool bibtex biber pandoc latexmk]
        binaries.each do |bin|
          if system("command -v #{bin} >/dev/null 2>&1")
            puts "  [OK] #{bin}"
          else
            puts "  [MISSING] #{bin} - Consider installing via your OS package manager."
          end
        end
        puts ''
      end

      def init_config
        puts 'Checking Configuration...'
        if File.exist?(Dider::Config::CONFIG_FILE)
          puts "  [OK] Config exists at #{Dider::Config::CONFIG_FILE}"
        else
          Dider::Config.save(Dider::Config::DEFAULT_CONFIG)
          puts "  [CREATED] Default config created at #{Dider::Config::CONFIG_FILE}"
        end
      end
    end
  end
end
