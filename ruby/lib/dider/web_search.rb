# frozen_string_literal: true

require 'net/http'
require 'uri'
require_relative 'config'

module Dider
  class WebSearch
    DDG_LITE_URL = 'https://lite.duckduckgo.com/lite/'
    USER_AGENT = 'w3m/0.5.3 (Linux)'

    def self.search(query, provider: nil)
      new(provider: provider).search(query)
    end

    def initialize(provider: nil)
      @provider = provider || Config.get('search_provider') || 'duckduckgo'
    end

    def search(query)
      case @provider.to_s.downcase
      when 'serper' then search_serper(query)
      else search_duckduckgo(query)
      end
    end

    def find_dois(title, author = nil)
      q = [title, author, 'doi'].compact.join(' ')
      results = search(q)
      extract_dois(results[:text] || '')
    end

    private

    def search_duckduckgo(query)
      uri = URI("#{DDG_LITE_URL}?q=#{URI.encode_www_form_component(query)}")
      req = Net::HTTP::Get.new(uri)
      req['User-Agent'] = USER_AGENT

      res = Net::HTTP.start(uri.hostname, uri.port, use_ssl: true, open_timeout: 5, read_timeout: 8) do |http|
        http.request(req)
      end

      return { text: '', links: [] } unless res.is_a?(Net::HTTPSuccess)

      { text: res.body, links: extract_academic_links(res.body) }
    rescue StandardError => e
      warn "[WebSearch] DDG error: #{e.message}" if $VERBOSE
      { text: '', links: [] }
    end

    def search_serper(query)
      api_key = Config.get('serper_api_key')
      return search_duckduckgo(query) if api_key.to_s.empty?

      uri = URI('https://google.serper.dev/search')
      req = Net::HTTP::Post.new(uri, 'X-API-KEY' => api_key, 'Content-Type' => 'application/json')
      req.body = { q: query }.to_json

      res = Net::HTTP.start(uri.hostname, uri.port, use_ssl: true, open_timeout: 5, read_timeout: 8) do |http|
        http.request(req)
      end

      return { text: '', links: [] } unless res.is_a?(Net::HTTPSuccess)

      data = begin
        JSON.parse(res.body)
      rescue StandardError
        {}
      end
      snippets = (data['organic'] || []).map { |o| "#{o['title']} #{o['snippet']} #{o['link']}" }.join("\n")
      { text: snippets, links: extract_academic_links(snippets) }
    rescue StandardError
      search_duckduckgo(query)
    end

    def extract_dois(text)
      text.scan(%r{10\.\d{4,9}/[-._;()/:A-Za-z0-9]+})
          .map { |d| d.sub(/[.,;)>]+$/, '') }
          .uniq
    end

    def extract_academic_links(text)
      urls = text.scan(%r{https?://[^\s"'<>]+})
      urls.grep(/acm\.org|doi\.org|springer\.com|siam\.org|ieee\.org|dblp\.org/).uniq
    end
  end
end
