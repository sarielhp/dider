# frozen_string_literal: true

require 'latex/decode'

module Dider
  class KeyGenerator
    STOP_WORDS = %w[
      of and for on in to from via the with a an at by or into during including
      until against among throughout despite towards upon concerning about like
      through over before between after since without under within along following
      across behind beyond plus except but up out around down off above near
    ].freeze

    def self.generate(entry)
      new(entry).generate
    end

    def initialize(entry)
      @entry = entry
    end

    def generate
      authors = generate_authors
      title = generate_title
      year = generate_year

      "#{authors}-#{title}-#{year}"
    end

    private

    def generate_authors
      return 'key' unless @entry.has_field?(:author) || @entry.has_field?(:editor)

      names = @entry.has_field?(:author) ? @entry.author : @entry.editor
      return 'key' if names.nil? || names.empty?

      # Get initials of up to first 5 authors
      initials = names[0...5].map do |name|
        # BibTeX ruby handles name parsing, we extract the last name initial
        last = name.last.to_s
        clean_name(last)[0]
      end.compact.join.downcase

      initials.empty? ? 'key' : initials
    end

    def generate_title
      return 'notitle' unless @entry.has_field?(:title)

      title_str = @entry.title.to_s
      decoded = safe_decode(title_str)

      words = decoded.split(/\s+|[-—–]/).map { |w| w.downcase.gsub(/[^a-z0-9]/, '') }
      words.reject! { |w| w.empty? || STOP_WORDS.include?(w) }

      initials = words[0...5].map { |w| w[0] }.join
      initials.empty? ? 'notitle' : initials
    end

    def generate_year
      if @entry.has_field?(:year)
        year_str = @entry.year.to_s.strip
        year_str[-2..] || '00'
      else
        '00'
      end
    end

    def clean_name(str)
      safe_decode(str).gsub(/[^a-zA-Z]/, '')
    end

    def safe_decode(str)
      LaTeX.decode(str.to_s.dup.force_encoding('UTF-8').scrub)
    rescue StandardError
      str.to_s
    end
  end
end
