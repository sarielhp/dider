# frozen_string_literal: true

module Dider
  class Linter
    attr_reader :errors, :warnings

    def self.lint(bib, shortcuts = nil)
      new(bib, shortcuts).lint
    end

    def initialize(bib, shortcuts)
      @bib = bib
      @shortcuts = shortcuts
      @errors = []
      @warnings = []
    end

    def lint
      entries = @bib.data.grep(BibTeX::Entry)
      check_duplicates(entries)
      entries.each do |entry|
        check_required_fields(entry)
        check_unresolved_macros(entry)
        check_braces(entry)
        check_pages(entry)
        check_doi_url(entry)
      end
      { errors: @errors, warnings: @warnings }
    end

    private

    def check_duplicates(entries)
      keys = entries.map(&:key)
      duplicates = keys.select { |k| keys.count(k) > 1 }.uniq
      duplicates.each { |d| @errors << "Duplicate key found: #{d}" }
    end

    def check_required_fields(entry)
      case entry.type
      when :article
        add_error(entry, 'Missing journal') unless entry.has_field?(:journal)
        add_error(entry, 'Missing year') unless entry.has_field?(:year)
      when :inproceedings
        add_error(entry, 'Missing booktitle') unless entry.has_field?(:booktitle)
        add_error(entry, 'Missing year') unless entry.has_field?(:year)
      end
    end

    def check_unresolved_macros(entry)
      return unless @shortcuts

      # Assuming shortcuts is a ShortcutRegistry, but we really need the raw macros
      # Actually, BibTeX-Ruby resolves strings if they are known in the bibliography.
      # If they are NOT known, they will be left as unresolved symbols.
      entry.fields.each do |key, val|
        if val.is_a?(BibTeX::Value) && val.symbol? && !(@shortcuts.get_value(val.to_s) || @bib.strings.key?(val.to_s))
          add_error(entry, "Unresolved macro '#{val}' in field '#{key}'")
        end
      end
    end

    def check_braces(entry)
      entry.fields.each do |key, val|
        str = val.to_s
        open_braces = str.count('{')
        close_braces = str.count('}')
        add_error(entry, "Unbalanced braces in field '#{key}'") if open_braces != close_braces

        math_count = str.count('$')
        add_error(entry, "Unbalanced math $ delimiters in field '#{key}'") if math_count.odd?
      end
    end

    def check_pages(entry)
      return unless entry.has_field?(:pages)

      pages = entry.pages.to_s
      return unless pages.match?(/^\d+\s*-\s*\d+$/)

      add_warning(entry, "Single hyphen in pages '#{pages}'. Consider using double hyphen.")
    end

    def check_doi_url(entry)
      return unless entry.has_field?(:doi) && !entry.doi.to_s.match?(%r{^10\.\d{4,9}/[-._;()/:\w]+$})

      add_warning(entry, "Malformed DOI: #{entry.doi}")
    end

    def add_error(entry, msg)
      @errors << "[#{entry.key}] #{msg}"
    end

    def add_warning(entry, msg)
      @warnings << "[#{entry.key}] #{msg}"
    end
  end
end
