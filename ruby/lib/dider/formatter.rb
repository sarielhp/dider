# frozen_string_literal: true

require 'bibtex'

module Dider
  class Formatter
    INDENT = '  '
    FIELD_WIDTH = 12
    WRAP_COLUMN = 78
    CONTINUATION_INDENT = ' ' * 18

    PREFERRED_ORDER = %i[
      author
      title
      year
      journal
      booktitle
      school
      howpublished
      volume
      number
      pages
      doi
      url
      publisher
      editor
      series
      edition
      chapter
      address
      month
      note
      isbn
      issn
      archivePrefix
      eprint
      primaryClass
    ].freeze

    NUMERIC_FIELDS = %i[year volume number].freeze

    def self.format(target)
      new.format(target)
    end

    def self.format_entry(entry)
      new.format_entry(entry)
    end

    def self.write(target, file_path)
      File.write(file_path, format(target))
    end

    singleton_class.send(:alias_method, :save, :write)

    def format(target)
      case target
      when BibTeX::Bibliography
        format_bibliography(target)
      when BibTeX::Entry
        format_entry(target)
      else
        target.to_s
      end
    end

    def format_bibliography(bib)
      parts = []

      # Format @string macros if any
      bib.strings.each do |key, str_obj|
        val = str_obj.respond_to?(:value) ? str_obj.value : str_obj
        parts << "@string{#{key.to_s.upcase} = #{format_string_value(val)}}"
      end

      # Format entries
      entries = bib.data.grep(BibTeX::Entry)
      parts.concat(entries.map { |e| format_entry(e) })

      "#{parts.join("\n\n")}\n"
    end

    def format_entry(entry)
      ordered_fields = sort_fields(entry)
      lines = ["@#{entry.type}{#{entry.key},"]

      ordered_fields.each_with_index do |field_name, idx|
        val = entry[field_name]
        is_last = (idx == ordered_fields.size - 1)
        lines << format_field_line(field_name, val, is_last)
      end

      lines << '}'
      lines.join("\n")
    end

    private

    def sort_fields(entry)
      fields = entry.fields.keys.reject { |f| %i[key type keyent].include?(f.to_sym) }
      known, unknown = fields.partition { |f| PREFERRED_ORDER.include?(f.to_sym) }

      sorted_known = known.sort_by { |f| PREFERRED_ORDER.index(f.to_sym) }
      sorted_unknown = unknown.sort_by(&:to_s)

      sorted_known + sorted_unknown
    end

    def format_field_line(field_name, val, is_last)
      prefix = format_field_prefix(field_name)
      val_str = format_field_value(field_name, val)
      comma = is_last ? '' : ','

      wrap_field_value(prefix, val_str, comma)
    end

    def format_field_prefix(field_name)
      name_str = field_name.to_s
      if name_str.length <= FIELD_WIDTH
        "#{INDENT}#{name_str.ljust(FIELD_WIDTH)} = "
      else
        "#{INDENT}#{name_str} = "
      end
    end

    def format_field_value(field_name, val)
      if macro_value?(val)
        val.to_s.upcase
      else
        raw = val.to_s.strip
        if (NUMERIC_FIELDS.include?(field_name.to_sym) && raw =~ /^\d+$/) ||
           (raw.start_with?('{') && raw.end_with?('}'))
          raw
        elsif raw.start_with?('"') && raw.end_with?('"')
          "{#{raw[1..-2]}}"
        else
          "{#{raw}}"
        end
      end
    end

    def macro_value?(val)
      return true if val.is_a?(BibTeX::Value) && val.symbol?
      return true if val.is_a?(Symbol)

      false
    end

    def format_string_value(val)
      raw = val.to_s.strip
      raw =~ /^\d+$/ ? raw : "{#{raw}}"
    end

    def wrap_field_value(prefix, val_str, comma)
      initial_line = "#{prefix}#{val_str}#{comma}"
      return initial_line if initial_line.length <= WRAP_COLUMN || !val_str.start_with?('{')

      inner = val_str[1..-2] # Strip outer braces
      words = inner.split(/\s+/)
      return initial_line if words.size <= 1

      build_wrapped_lines(prefix, words, comma)
    end

    def build_wrapped_lines(prefix, words, comma)
      lines = []
      current_line = "#{prefix}{#{words.shift}"

      words.each do |word|
        if "#{current_line} #{word}".length > WRAP_COLUMN
          lines << current_line
          current_line = "#{CONTINUATION_INDENT}#{word}"
        else
          current_line += " #{word}"
        end
      end

      lines << "#{current_line}}#{comma}"
      lines.join("\n")
    end
  end
end
