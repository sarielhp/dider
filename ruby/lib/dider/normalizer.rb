# frozen_string_literal: true

module Dider
  class Normalizer
    JUNK_FIELDS = %i[timestamp bibsource biburl keyent].freeze

    def self.normalize(entry, shortcut_registry = nil)
      new(entry, shortcut_registry).normalize
    end

    def initialize(entry, shortcut_registry)
      @entry = entry
      @shortcut_registry = shortcut_registry
    end

    def normalize
      strip_junk_fields
      normalize_dashes
      apply_venue_shortcuts if @shortcut_registry
      @entry
    end

    private

    def strip_junk_fields
      JUNK_FIELDS.each do |field|
        @entry.delete(field) if @entry.has_field?(field)
      end
    end

    def normalize_dashes
      if @entry.has_field?(:pages)
        pages_val = @entry.pages.to_s
        # Replace simple hyphens or en-dashes with double hyphens for LaTeX
        # Matches digits separated by 1 hyphen or en-dash/em-dash
        pages_val.gsub!(/(\d+)\s*[-—–]\s*(\d+)/, '\1--\2')
        @entry.pages = pages_val
      end

      # Clean up en-dashes in title without destroying formatting
      return unless @entry.has_field?(:title)

      title_val = @entry.title.to_s
      title_val.gsub!(/[—–]/, '-')
      @entry.title = title_val
    end

    def apply_venue_shortcuts
      %i[journal booktitle].each do |field|
        next unless @entry.has_field?(field)

        # Skip if it's already an unquoted macro
        next if @entry[field].is_a?(BibTeX::Value) && !@entry[field].atomic? && @entry[field].symbol?

        venue_str = @entry[field].to_s
        shortcut_key = @shortcut_registry.find_key_for(venue_str)

        if shortcut_key
          # Replace with macro
          @entry[field] = BibTeX::Value.new(shortcut_key.to_sym)
        end
      end
    end
  end
end
