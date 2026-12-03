# frozen_string_literal: true

require 'colorize'
require_relative '../config'

module Dider
  class CLI
    class ConfigCommand
      def run(args)
        subcommand = args.shift

        case subcommand
        when 'show' then show_config
        when 'set-main' then set_config('main_bib', args[0])
        when 'reset-main' then set_config('main_bib', '')
        when 'set-shortcuts' then set_config('shortcuts_bib', args[0])
        when 'set-key' then set_config('gemini_api_key', args[0])
        when 'set-ai' then set_boolean_config('enable_ai', args[0])
        when 'set-web-search' then set_boolean_config('enable_web_search', args[0])
        when 'set-search-provider' then set_config('search_provider', args[0])
        when 'guide-gemini', 'setup-gemini' then show_gemini_guide
        else show_usage
        end
      end

      private

      def show_usage
        puts 'Usage: dider config <command> [arguments]'
        puts "\nCommands:"
        puts '  show                              Display current settings'
        puts '  set-main <path>                   Set default bibliography file'
        puts '  reset-main                        Clear default bibliography'
        puts '  set-shortcuts <path>              Set shortcuts.bib file'
        puts '  set-key <api_key>                 Set Google Gemini API key'
        puts '  set-ai <on|off>                   Enable or disable AI features'
        puts '  set-web-search <on|off>           Enable or disable Web Search'
        puts '  set-search-provider <provider>    Set provider (duckduckgo, serper, brave)'
        puts '  guide-gemini                      Instructions for getting a free Gemini key'
        exit 1
      end

      def show_config
        config = Dider::Config.load
        resolved_key = Dider::Config.gemini_api_key
        puts "Configuration (loaded from #{Dider::Config::CONFIG_FILE}):".bold
        config.each do |key, value|
          display_val = key == 'gemini_api_key' && !value.to_s.empty? ? '[REDACTED]'.yellow : value
          puts "  #{key}: #{display_val}"
        end
        puts "\nResolved Gemini Key Source:".bold
        if resolved_key
          masked = "#{resolved_key[0..3]}...#{resolved_key[-4..]}"
          puts "  Active key: #{masked.green} (AI features #{'READY'.green})"
        else
          puts "  #{'No key detected'.red}. Run #{'dider config guide-gemini'.cyan} for free setup."
        end
      end

      def set_config(key, value)
        if value.nil?
          puts "Error: Missing value for #{key}".red
          exit 1
        end

        value = File.expand_path(value) if %w[main_bib shortcuts_bib].include?(key) && !value.empty?

        Dider::Config.set(key, value)
        puts "Successfully updated #{key}."
      end

      def set_boolean_config(key, value)
        bool_val = %w[on true 1 yes].include?(value.to_s.downcase)
        Dider::Config.set(key, bool_val)
        status = bool_val ? 'enabled'.green : 'disabled'.yellow
        puts "Successfully #{status} #{key}."
      end

      def show_gemini_guide
        puts <<~GUIDE
          #{'=== How to Get a Free Google Gemini API Key ==='.cyan.bold}

          dider uses Google Gemini Flash (e.g. gemini-3.8-flash) for:
            - Resolving unpublished/working titles to archival published papers
            - Semantic disambiguation of minor title discrepancies and typos
            - Synthesizing @string journal and conference abbreviations

          #{'Step 1: Get your free key'.bold}
            1. Open: #{'https://aistudio.google.com/app/apikey'.underline}
            2. Sign in with any Google account.
            3. Click #{'"Create API Key"'.green.bold}.
            4. Copy your key (starts with AIza... or AQ.A...).
            #{'Note:'.yellow} Google AI Studio provides 15 requests/minute for FREE at zero cost.

          #{'Step 2: Save your key in dider'.bold}
            Run either of the following commands:
              #{'dider config set-key <YOUR_COPIED_KEY>'.cyan}
            Or set it as an environment variable in your ~/.bashrc or ~/.zshrc:
              #{'export GEMINI_API_KEY="<YOUR_COPIED_KEY>"'.cyan}

          #{'Step 3: Verification'.bold}
            Run #{'dider config show'.cyan} to confirm that your active key is detected!
        GUIDE
      end
    end
  end
end
