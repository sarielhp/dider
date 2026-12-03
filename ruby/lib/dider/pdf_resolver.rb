# frozen_string_literal: true

require 'net/http'
require 'uri'
require 'json'

module Dider
  class PdfResolver
    USER_AGENT = 'Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/120.0.0.0 Safari/537.36'
    TIMEOUT = 10

    def self.resolve(entry)
      new(entry).resolve
    end

    def initialize(entry)
      @entry = entry
    end

    def resolve
      from_arxiv ||
        from_direct_url ||
        from_semantic_scholar ||
        from_unpaywall ||
        from_doi_meta
    end

    private

    def from_arxiv
      arxiv_id = extract_arxiv_id
      return nil unless arxiv_id

      "https://arxiv.org/pdf/#{arxiv_id}.pdf"
    end

    def extract_arxiv_id
      if @entry.has_field?(:eprint)
        eprint = @entry.eprint.to_s.strip
        return eprint if eprint =~ /^\d{4}\.\d{4,5}(v\d+)?$/ || eprint =~ %r{^[a-z-]+(\.[a-z-]+)?/\d{7}$}
      end

      url = @entry.has_field?(:url) ? @entry.url.to_s : ''
      return Regexp.last_match(2) if url =~ %r{arxiv\.org/(abs|pdf)/([a-z-]+(\.[a-z-]+)?/\d{7}|\d{4}\.\d{4,5})}i

      journal = @entry.has_field?(:journal) ? @entry.journal.to_s : ''
      return Regexp.last_match(1) if journal =~ /arxiv.*?(\d{4}\.\d{4,5})/i

      nil
    end

    def from_direct_url
      return nil unless @entry.has_field?(:url)

      url = @entry.url.to_s.strip
      url if url =~ /\.pdf(\?.*)?$/i
    end

    def from_semantic_scholar
      doi = extract_doi
      return nil unless doi

      uri = URI("https://api.semanticscholar.org/graph/v1/paper/DOI:#{doi}?fields=openAccessPdf")
      res = fetch_http(uri)
      return nil unless res.is_a?(Net::HTTPSuccess)

      data = begin
        JSON.parse(res.body)
      rescue StandardError
        nil
      end
      data&.dig('openAccessPdf', 'url')
    end

    def from_unpaywall
      doi = extract_doi
      return nil unless doi

      uri = URI("https://api.unpaywall.org/v2/#{doi}?email=researcher@illinois.edu")
      res = fetch_http(uri)
      return nil unless res.is_a?(Net::HTTPSuccess)

      data = begin
        JSON.parse(res.body)
      rescue StandardError
        nil
      end
      data&.dig('best_oa_location', 'url_for_pdf')
    end

    def from_doi_meta
      doi = extract_doi
      return nil unless doi

      landing_url = resolve_redirects("https://doi.org/#{doi}")
      return nil unless landing_url

      extract_meta_pdf_url(landing_url)
    end

    def extract_doi
      return nil unless @entry.has_field?(:doi)

      doi = @entry.doi.to_s.strip
      doi.gsub(%r{^https?://(dx\.)?doi\.org/}, '')
    end

    def extract_meta_pdf_url(landing_url)
      uri = URI(landing_url)
      res = fetch_http(uri)
      return nil unless res.is_a?(Net::HTTPSuccess)

      html = res.body
      if html =~ /name=["']citation_pdf_url["']\s+content=["']([^"']+)["']/i ||
         html =~ /content=["']([^"']+)["']\s+name=["']citation_pdf_url["']/i
        match = Regexp.last_match(1)
        begin
          return URI.join(landing_url, match).to_s
        rescue StandardError
          match
        end
      end

      nil
    end

    def resolve_redirects(url, max_redirects = 5)
      current = url
      max_redirects.times do
        uri = begin
          URI(current)
        rescue StandardError
          nil
        end
        return current unless uri

        res = fetch_http(uri, head_only: true)
        return current unless res.is_a?(Net::HTTPRedirection) && res['location']

        current = URI.join(current, res['location']).to_s
      end
      current
    end

    def fetch_http(uri, head_only: false)
      http = Net::HTTP.new(uri.host, uri.port)
      http.use_ssl = (uri.scheme == 'https')
      http.open_timeout = TIMEOUT
      http.read_timeout = TIMEOUT

      req = head_only ? Net::HTTP::Head.new(uri) : Net::HTTP::Get.new(uri)
      req['User-Agent'] = USER_AGENT
      req['Accept'] = 'text/html,application/xhtml+xml,application/xml;q=0.9,*/*;q=0.8'
      http.request(req)
    rescue StandardError
      nil
    end
  end
end
