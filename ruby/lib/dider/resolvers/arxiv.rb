# frozen_string_literal: true

require_relative 'base'

module Dider
  module Resolvers
    class Arxiv < Base
      API_URL = 'http://export.arxiv.org/api/query'
      ARXIV_ID_REGEX = %r{(?:arxiv(?:\.org/(?:abs|pdf)/|:)|10\.48550/arXiv\.)(\d{4}\.\d{4,5}(?:v\d+)?|[a-z-]+/\d{7})}i

      def resolve(entry)
        arxiv_id = extract_arxiv_id(entry)
        if arxiv_id
          resolve_by_id(arxiv_id)
        else
          resolve_by_title(entry)
        end
      rescue StandardError => e
        warn "[Arxiv] Error resolving entry: #{e.message}" if $DEBUG
        []
      end

      private

      def extract_arxiv_id(entry)
        candidates = [
          entry[:eprint],
          entry[:doi],
          entry[:url],
          entry[:note],
          entry[:journal]
        ].compact.map(&:to_s)

        candidates.each do |val|
          if val =~ ARXIV_ID_REGEX
            return ::Regexp.last_match(1)
          elsif val =~ /\A\d{4}\.\d{4,5}(?:v\d+)?\z/
            return val
          end
        end
        nil
      end

      def resolve_by_id(id)
        clean_id = id.sub(/v\d+\z/, '')
        uri = URI(API_URL)
        uri.query = URI.encode_www_form(id_list: clean_id, max_results: '1')
        body = http_get(uri)
        return [] unless body

        parse_atom(body, default_id: clean_id)
      end

      def resolve_by_title(entry)
        title = entry_title(entry)
        return [] unless title && !title.empty?

        uri = URI(API_URL)
        uri.query = "search_query=ti:%22#{URI.encode_www_form_component(title)}%22&max_results=3"
        body = http_get(uri)
        return [] unless body

        parse_atom(body)
      end

      def parse_atom(body, default_id: nil)
        entries = body.scan(%r{<entry>(.*?)</entry>}m).flatten
        entries.filter_map do |xml|
          title = xml[%r{<title>(.*?)</title>}m, 1]&.gsub(/\s+/, ' ')&.strip
          next unless title

          id = xml[%r{<id>https?://arxiv\.org/abs/(.*?)</id>}, 1] || default_id
          clean_id = id&.sub(/v\d+\z/, '')
          doi = xml[%r{<arxiv:doi.*?>(.*?)</arxiv:doi>}, 1] || (clean_id ? "10.48550/arXiv.#{clean_id}" : nil)
          year = xml[/<published>(\d{4})/, 1]
          authors = xml.scan(%r{<author>\s*<name>(.*?)</name>}m).flatten.map(&:strip)

          Candidate.new(
            source: :arxiv,
            title: title,
            authors: authors,
            year: year,
            doi: doi,
            url: clean_id ? "https://arxiv.org/abs/#{clean_id}" : nil,
            journal: 'arXiv preprint'
          )
        end
      end
    end
  end
end
