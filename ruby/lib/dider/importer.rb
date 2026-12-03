# frozen_string_literal: true

require_relative 'fetcher'
require_relative 'normalizer'
require_relative 'key_generator'
require_relative 'resolvers/dblp'
require_relative 'resolvers/crossref'
require_relative 'resolvers/arxiv'

module Dider
  class Importer
    def self.import(source, shortcuts = nil)
      new(source, shortcuts).import
    end

    def initialize(source, shortcuts)
      @source = source.to_s.strip
      @shortcuts = shortcuts
    end

    def import
      entry = resolve_source
      return nil unless entry

      Normalizer.normalize(entry, @shortcuts)
      entry.key = KeyGenerator.generate(entry)
      entry
    end

    private

    def resolve_source
      case @source
      when %r{\A10\.\d{4,9}/[-._;()/:\w]+\z}
        Fetcher.fetch_doi(@source)
      when %r{arxiv\.org/abs/(\d+\.\d+)}i, /\A(?:arXiv:)?(\d{4}\.\d{4,5})\z/i
        id = ::Regexp.last_match(1)
        Fetcher.fetch_doi("10.48550/arXiv.#{id}") || Fetcher.fetch_arxiv(id)
      when %r{\Ajournals/[a-zA-Z0-9_]+/[a-zA-Z0-9_]+\z}, %r{\Aconf/[a-zA-Z0-9_]+/[a-zA-Z0-9_]+\z}
        Fetcher.fetch_dblp(@source)
      else
        resolve_by_title_search
      end
    end

    def resolve_by_title_search
      dummy = BibTeX::Entry.new
      dummy.title = @source
      cand = Resolvers::Dblp.new.resolve(dummy).first ||
             Resolvers::Crossref.new.resolve(dummy).first
      cand&.to_entry
    end
  end
end
