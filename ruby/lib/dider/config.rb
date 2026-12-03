# frozen_string_literal: true

require 'json'
require 'fileutils'

module Dider
  class Config
    CONFIG_DIR = File.expand_path('~/.config/dider')
    CONFIG_FILE = File.join(CONFIG_DIR, 'config.json')
    SYSTEM_GEMINI_KEY_FILE = File.expand_path('~/.config/gemini/api_key')

    DEFAULT_CONFIG = {
      'main_bib' => '',
      'shortcuts_bib' => '',
      'gemini_api_key' => '',
      'enable_ai' => true,
      'enable_web_search' => true,
      'search_provider' => 'duckduckgo',
      'gemini_model' => 'gemini-3.5-flash'
    }.freeze

    def self.load
      return DEFAULT_CONFIG.dup unless File.exist?(CONFIG_FILE)

      begin
        content = JSON.parse(File.read(CONFIG_FILE))
        DEFAULT_CONFIG.merge(content)
      rescue JSON::ParserError
        DEFAULT_CONFIG.dup
      end
    end

    def self.save(config_hash)
      FileUtils.mkdir_p(CONFIG_DIR)
      File.write(CONFIG_FILE, JSON.pretty_generate(config_hash))
    end

    def self.get(key)
      load[key.to_s]
    end

    def self.set(key, value)
      config = load
      config[key.to_s] = value
      save(config)
    end

    def self.gemini_api_key
      env_key = ENV['GEMINI_API_KEY'] || ENV.fetch('GOOGLE_API_KEY', nil)
      return env_key.strip if env_key && !env_key.strip.empty?

      cfg_key = get('gemini_api_key')
      return cfg_key.to_s.strip if cfg_key && !cfg_key.to_s.strip.empty?

      if File.exist?(SYSTEM_GEMINI_KEY_FILE)
        sys_key = File.read(SYSTEM_GEMINI_KEY_FILE).strip
        return sys_key unless sys_key.empty?
      end

      nil
    end

    def self.ai_enabled?
      get('enable_ai') && !gemini_api_key.nil?
    end

    def self.web_search_enabled?
      get('enable_web_search')
    end
  end
end
