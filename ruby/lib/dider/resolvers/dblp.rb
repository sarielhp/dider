# frozen_string_literal: true

require_relative 'base'

module Dider
  module Resolvers
    class Dblp < Base
      SEARCH_URL = 'https://dblp.org/search/publ/api'

      def resolve(entry)
        query = build_query(entry)
        return [] if query.empty?

        uri = URI(SEARCH_URL)
        uri.query = URI.encode_www_form(format: 'json', h: '3', q: query)

        body = http_get(uri)
        return [] unless body

        parse_response(body)
      rescue StandardError => e
        warn "[Dblp] Error resolving entry: #{e.message}" if $DEBUG
        []
      end

      private

      def build_query(entry)
        title = entry_title(entry)
        return '' unless title && !title.empty?

        author = entry_author(entry)
        first_author = author&.split(/\s+(?:and|&)\s+/i)&.first
        last_name = first_author&.split&.last

        [last_name, title].compact.join(' ')
      end

      def parse_response(body)
        data = JSON.parse(body)
        hits = data.dig('result', 'hits', 'hit')
        return [] unless hits

        hits = [hits] unless hits.is_a?(Array)
        hits.filter_map { |hit| build_candidate(hit['info']) }
      end

      def build_candidate(info)
        return nil unless info && info['title']

        Candidate.new(
          source: :dblp,
          title: clean_title(info['title']),
          authors: extract_authors(info['authors']),
          year: info['year'],
          doi: info['doi'],
          url: info['ee'],
          journal: info['type'] == 'Journal Articles' ? info['venue'] : nil,
          booktitle: info['type'] == 'Journal Articles' ? nil : info['venue'],
          volume: info['volume'],
          pages: info['pages']
        )
      end

      def clean_title(title)
        title.to_s.sub(/\.\z/, '').strip
      end

      def extract_authors(authors_hash)
        return [] unless authors_hash && authors_hash['author']

        authors = authors_hash['author']
        authors = [authors] unless authors.is_a?(Array)
        authors.filter_map do |a|
          name = a.is_a?(Hash) ? a['text'] : a.to_s
          name&.sub(/\s+\d{4}\z/, '')&.strip
        end
      end
    end
  end
end
