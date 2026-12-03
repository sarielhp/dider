# frozen_string_literal: true

require 'net/http'
require 'uri'
require 'json'
require 'latex/decode'
require_relative 'candidate'

module Dider
  module Resolvers
    class Base
      USER_AGENT = 'dider/0.1.1 (mailto:sariel@illinois.edu)'
      DEFAULT_TIMEOUT = 8

      def resolve(_entry)
        raise NotImplementedError, "#{self.class} must implement #resolve"
      end

      protected

      def http_get(url_or_uri, headers = {}, limit = 5)
        return nil if limit <= 0

        uri = url_or_uri.is_a?(URI) ? url_or_uri : URI(url_or_uri)
        req = Net::HTTP::Get.new(uri)
        req['User-Agent'] = USER_AGENT
        headers.each { |k, v| req[k] = v }

        res = execute_request(uri, req)
        handle_response(res, headers, limit)
      rescue StandardError => e
        warn "[#{self.class.name}] HTTP error: #{e.message}" if $DEBUG
        nil
      end

      def execute_request(uri, req)
        Net::HTTP.start(
          uri.hostname,
          uri.port,
          use_ssl: uri.scheme == 'https',
          open_timeout: DEFAULT_TIMEOUT,
          read_timeout: DEFAULT_TIMEOUT
        ) do |http|
          http.request(req)
        end
      end

      def handle_response(res, headers, limit)
        case res
        when Net::HTTPSuccess
          res.body
        when Net::HTTPRedirection
          location = res['location']
          location ? http_get(location, headers, limit - 1) : nil
        end
      end

      def clean_query(text)
        return '' if text.nil?

        clean = text.to_s.dup.force_encoding('UTF-8').scrub
        decoded = begin
          LaTeX.decode(clean)
        rescue StandardError
          clean
        end
        decoded.gsub(/[^\p{Alnum}\s-]/, ' ').gsub(/\s+/, ' ').strip
      end

      def entry_title(entry)
        return nil unless entry.has_field?(:title)

        clean_query(entry.title.to_s)
      end

      def entry_author(entry)
        return nil unless entry.has_field?(:author)

        clean_query(entry.author.to_s)
      end

      def entry_doi(entry)
        return nil unless entry.has_field?(:doi)

        doi_str = entry.doi.to_s.strip
        doi_str.sub(%r{^https?://(dx\.)?doi\.org/}, '')
      end

      def entry_year(entry)
        return nil unless entry.has_field?(:year)

        entry.year.to_s[/\d{4}/]
      end
    end
  end
end
