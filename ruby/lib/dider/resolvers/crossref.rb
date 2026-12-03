# frozen_string_literal: true

require_relative 'base'

module Dider
  module Resolvers
    class Crossref < Base
      BASE_URL = 'https://api.crossref.org/works'

      def resolve(entry)
        doi = entry_doi(entry)
        return resolve_by_doi(doi) if doi && !doi.empty?

        resolve_by_query(entry)
      rescue StandardError => e
        warn "[Crossref] Error resolving entry: #{e.message}" if $DEBUG
        []
      end

      private

      def resolve_by_doi(doi)
        uri = URI("#{BASE_URL}/#{URI.encode_www_form_component(doi)}")
        body = http_get(uri)
        return [] unless body

        data = JSON.parse(body)
        item = data['message']
        item ? [build_candidate(item)].compact : []
      end

      def resolve_by_query(entry)
        title = entry_title(entry)
        return [] unless title && !title.empty?

        params = { 'query.title' => title, 'rows' => '3' }
        author = entry_author(entry)
        params['query.author'] = author if author && !author.empty?

        uri = URI(BASE_URL)
        uri.query = URI.encode_www_form(params)
        body = http_get(uri)
        return [] unless body

        data = JSON.parse(body)
        items = data.dig('message', 'items') || []
        items.filter_map { |item| build_candidate(item) }
      end

      def build_candidate(item)
        title = item['title']&.first
        return nil unless title

        is_journal = item['type'] == 'journal-article'
        container = item['container-title']&.first

        Candidate.new(
          source: :crossref,
          title: title.strip,
          authors: extract_authors(item['author']),
          year: extract_year(item),
          doi: item['DOI'],
          url: item['URL'] || (item['DOI'] ? "https://doi.org/#{item['DOI']}" : nil),
          journal: is_journal ? container : nil,
          booktitle: is_journal ? nil : container,
          volume: item['volume'],
          pages: item['page'],
          publisher: item['publisher']
        )
      end

      def extract_authors(authors)
        return [] unless authors.is_a?(Array)

        authors.filter_map do |a|
          next unless a.is_a?(Hash)

          given = a['given']
          family = a['family']
          [given, family].compact.join(' ') if family
        end
      end

      def extract_year(item)
        date_parts = item.dig('published-print', 'date-parts', 0) ||
                     item.dig('issued', 'date-parts', 0) ||
                     item.dig('published-online', 'date-parts', 0)
        date_parts&.first&.to_s
      end
    end
  end
end
