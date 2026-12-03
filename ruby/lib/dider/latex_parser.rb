# frozen_string_literal: true

module Dider
  class LatexParser
    def self.extract_keys(tex_path)
      new(tex_path).extract_keys
    end

    def initialize(tex_path)
      @tex_path = File.expand_path(tex_path)
      @keys = []
    end

    def extract_keys
      parse_file(@tex_path)
      @keys.uniq
    end

    private

    def parse_file(path)
      return unless File.exist?(path)

      content = File.read(path)

      # Match standard citation commands: \cite{a,b}, \citep{c}, etc.
      # Simplified regex matching \cite...{...}
      content.scan(/\\cite[a-zA-Z*]*\s*(?:\[[^\]]*\])?\s*\{([^}]+)\}/) do |match|
        keys = match.first.split(',').map(&:strip)
        @keys.concat(keys)
      end

      # Recursively parse inputs and includes
      content.scan(/\\(?:input|include)\s*\{([^}]+)\}/) do |match|
        inc_path = match.first
        inc_path += '.tex' unless inc_path.end_with?('.tex')
        full_inc_path = File.join(File.dirname(path), inc_path)
        parse_file(full_inc_path)
      end
    end
  end
end
