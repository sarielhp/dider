# frozen_string_literal: true

require 'bibtex'

module Dider
  class ShortcutRegistry
    def self.load(file_path = Config.get('shortcuts_bib'))
      new(file_path)
    end

    def initialize(file_path)
      @file_path = file_path
      @registry = {}
      @reverse_registry = {} # Maps normalized string value to macro key
      load_file if @file_path && File.exist?(@file_path)
    end

    def load_file
      bib = BibTeX.open(@file_path)
      bib.strings.each do |string|
        key = string.name.to_s
        val = string.value.to_s.strip
        @registry[key] = val
        @reverse_registry[normalize_venue(val)] = key
      end
    rescue StandardError => e
      puts "Warning: Could not load shortcuts from #{@file_path}: #{e.message}"
    end

    def find_key_for(venue_name)
      normalized = normalize_venue(venue_name)
      @reverse_registry[normalized]
    end

    def get_value(key)
      @registry[key.to_s]
    end

    private

    def normalize_venue(name)
      name.downcase.gsub(/[^a-z0-9]/, '')
    end
  end
end
