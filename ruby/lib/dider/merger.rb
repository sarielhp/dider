# frozen_string_literal: true

require 'fuzzy_string_match'

module Dider
  class Merger
    def self.merge(source_bib, target_bib)
      new(source_bib, target_bib).merge
    end

    def initialize(source_bib, target_bib)
      @source_bib = source_bib
      @target_bib = target_bib
      @jarowinkler = FuzzyStringMatch::JaroWinkler.create(:native)
    end

    def merge
      @source_bib.data.grep(BibTeX::Entry).each do |source_entry|
        match = find_duplicate(source_entry)

        if match
          # For now, just skip or overwrite. We will skip to be safe.
          puts "Duplicate found for [#{source_entry.key}] -> [#{match.key}]. Skipping."
        else
          # Add to target
          @target_bib << source_entry
        end
      end
      @target_bib
    end

    private

    def find_duplicate(entry)
      return nil unless entry.has_field?(:title)

      source_title = entry.title.to_s.downcase.gsub(/[^a-z0-9]/, '')

      @target_bib.data.grep(BibTeX::Entry).find do |target_entry|
        if target_entry.has_field?(:title)
          target_title = target_entry.title.to_s.downcase.gsub(/[^a-z0-9]/, '')
          distance = @jarowinkler.getDistance(source_title, target_title)
          distance > 0.95
        else
          false
        end
      end
    end
  end
end
