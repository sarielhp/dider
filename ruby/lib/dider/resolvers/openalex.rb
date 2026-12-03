# frozen_string_literal: true

require_relative 'base'

module Dider
  module Resolvers
    class OpenAlex < Base
      BASE_URL = 'https://api.openalex.org/works'

      def resolve(entry)
        doi = entry_doi(entry)
        return resolve_by_doi(doi) if doi && !doi.empty?

        resolve_by_query(entry)
      rescue StandardError => e
        warn "[OpenAlex] Error resolving entry: #{e.message}" if $DEBUG
        []
      end

      private

      def resolve_by_doi(doi)
        clean_doi = doi.sub(%r{\Ahttps?://(dx\.)?doi\.org/}, '')
        uri = URI("#{BASE_URL}/https://doi.org/#{clean_doi}")
        body = http_get(uri)
        return [] unless body

        data = JSON.parse(body)
        [build_candidate(data)].compact
      end

      def resolve_by_query(entry)
        title = entry_title(entry)
        return [] unless title && !title.empty?

        uri = URI(BASE_URL)
        uri.query = URI.encode_www_form(
          'filter' => "title.search:#{title}",
          'per-page' => '3'
        )
        body = http_get(uri)
        return [] unless body

        data = JSON.parse(body)
        results = data['results'] || []
        results.filter_map { |res| build_candidate(res) }
      end

      def build_candidate(work)
        title = work['title']
        return nil unless title

        primary_loc = work['primary_location'] || {}
        source = primary_loc['source'] || {}
        venue = source['display_name']
        is_journal = source['type'] == 'journal'
        doi = work['doi']&.sub(%r{\Ahttps?://doi\.org/}, '')

        Candidate.new(
          source: :openalex,
          title: title.strip,
          authors: extract_authors(work['authorships']),
          year: work['publication_year']&.to_s,
          doi: doi,
          url: primary_loc['landing_page_url'] || work['doi'],
          journal: is_journal ? venue : nil,
          booktitle: is_journal ? nil : venue,
          volume: work.dig('biblio', 'volume'),
          pages: format_pages(work['biblio'])
        )
      end

      def extract_authors(authorships)
        return [] unless authorships.is_a?(Array)

        authorships.filter_map do |a|
          author_obj = a['author']
          author_obj ? author_obj['display_name'] : nil
        end
      end

      def format_pages(biblio)
        return nil unless biblio

        first = biblio['first_page']
        last = biblio['last_page']
        return nil unless first

        last ? "#{first}--#{last}" : first.to_s
      end
    end
  end
end
