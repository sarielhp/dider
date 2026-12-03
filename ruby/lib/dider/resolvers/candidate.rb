# frozen_string_literal: true

module Dider
  module Resolvers
    class Candidate
      attr_accessor :source, :title, :authors, :year, :doi, :url,
                    :journal, :booktitle, :volume, :pages, :publisher

      def initialize(source:, **fields)
        @source = source
        @title = fields[:title]
        @authors = fields[:authors] || []
        @year = fields[:year]&.to_s
        @doi = fields[:doi]
        @url = fields[:url]
        @journal = fields[:journal]
        @booktitle = fields[:booktitle]
        @volume = fields[:volume]&.to_s
        @pages = fields[:pages]&.to_s
        @publisher = fields[:publisher]
      end

      def to_h
        {
          source: @source,
          title: @title,
          authors: @authors,
          year: @year,
          doi: @doi,
          url: @url,
          journal: @journal,
          booktitle: @booktitle,
          volume: @volume,
          pages: @pages,
          publisher: @publisher
        }.compact
      end

      def to_entry
        require 'bibtex'
        entry = BibTeX::Entry.new
        entry.type = @journal ? :article : :inproceedings
        entry.title = @title if @title
        entry.author = @authors.join(' and ') unless @authors.empty?
        entry.year = @year if @year
        entry.doi = @doi if @doi
        entry.url = @url if @url
        entry.journal = @journal if @journal
        entry.booktitle = @booktitle if @booktitle
        entry.volume = @volume if @volume
        entry.pages = @pages if @pages
        entry.publisher = @publisher if @publisher
        entry
      end
    end
  end
end
