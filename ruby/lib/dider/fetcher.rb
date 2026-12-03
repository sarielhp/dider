# frozen_string_literal: true

require 'net/http'
require 'uri'
require 'json'
require 'bibtex'

module Dider
  class Fetcher
    def self.fetch_doi(doi)
      uri = URI("https://doi.org/#{doi}")
      req = Net::HTTP::Get.new(uri)
      req['Accept'] = 'application/x-bibtex'

      res = Net::HTTP.start(uri.hostname, uri.port, use_ssl: true) do |http|
        http.request(req)
      end

      # Follow redirects for doi.org
      if res.is_a?(Net::HTTPRedirection)
        uri = URI(res['location'])
        req = Net::HTTP::Get.new(uri)
        req['Accept'] = 'application/x-bibtex'
        res = Net::HTTP.start(uri.hostname, uri.port, use_ssl: uri.scheme == 'https') do |http|
          http.request(req)
        end
      end

      return unless res.is_a?(Net::HTTPSuccess)

      BibTeX.parse(res.body).data.first
    end

    def self.fetch_dblp(key)
      # Direct DBLP bibtex export API
      uri = URI("https://dblp.org/rec/#{key}.bib")
      res = Net::HTTP.get_response(uri)

      return unless res.is_a?(Net::HTTPSuccess)

      BibTeX.parse(res.body).data.first
    end

    def self.fetch_arxiv(id)
      # Create dummy entry with standard arxiv DOI
      entry = BibTeX::Entry.new
      entry.type = :article
      entry.doi = "10.48550/arXiv.#{id}"
      entry
    end
  end
end
