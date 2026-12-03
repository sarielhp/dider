# frozen_string_literal: true

require 'net/http'
require 'json'
require 'uri'
require_relative 'config'

module Dider
  class GeminiClient
    BASE_URL = 'https://generativelanguage.googleapis.com/v1beta/models'
    MIN_REQUEST_INTERVAL = 4.0 # 15 RPM safety limit for free tier

    def initialize(api_key = nil, model = nil)
      @api_key = api_key || Config.gemini_api_key
      @model = model || Config.get('gemini_model') || 'gemini-3.5-flash'
      @mutex = Mutex.new
      @last_request_time = 0.0
    end

    def available?
      !@api_key.nil? && !@api_key.empty?
    end

    def resolve_working_title(title, author = nil, year = nil)
      return nil unless available?

      prompt = <<~PROMPT
        An academic paper or manuscript was cited with working/informal title: "#{title}".
        Author: #{author || 'Unknown'}, Year: #{year || 'Unknown'}.
        If this work was published in a journal or conference under a different published title, identify the official published title, venue, year, and DOI (if known).
        Respond ONLY with a valid JSON object matching this schema:
        {
          "published_title": "string or null",
          "venue": "string or null",
          "year": "string or null",
          "doi": "string or null"
        }
      PROMPT

      res = post_generate(prompt)
      parse_json_response(res)
    end

    def confirm_match?(title_a, title_b)
      return false unless available?

      prompt = <<~PROMPT
        Determine if these two titles refer to the exact same academic work (accounting for subtitles, typos, or preprint vs published variants):
        Title 1: "#{title_a}"
        Title 2: "#{title_b}"
        Respond ONLY with a JSON object: {"same": true or false, "confidence": float between 0.0 and 1.0}
      PROMPT

      data = parse_json_response(post_generate(prompt))
      data && data['same'] == true && data['confidence'].to_f >= 0.75
    end

    def synthesize_shortcut(venue_name, sample_shortcuts = '')
      return nil unless available?

      prompt = <<~PROMPT
        Given this academic conference or journal venue: "#{venue_name}"
        and these existing @string macro shortcuts from a bibliography:
        #{sample_shortcuts}
        Generate the canonical @string macro definition following the exact naming convention.
        Output ONLY the @string line (e.g. @string{FOCS_2023 = "Proc. 64th Annu. IEEE Sympos. Found. Comput. Sci. (FOCS)"}).
      PROMPT

      text = post_generate(prompt)
      return nil if text.nil?

      match = text.strip.match(/@string\s*\{[^}]+\}/i)
      match&.to_s
    end

    private

    def pace_request
      @mutex.synchronize do
        now = Process.clock_gettime(Process::CLOCK_MONOTONIC)
        elapsed = now - @last_request_time
        sleep(MIN_REQUEST_INTERVAL - elapsed) if elapsed < MIN_REQUEST_INTERVAL
        @last_request_time = Process.clock_gettime(Process::CLOCK_MONOTONIC)
      end
    end

    def post_generate(prompt, retries = 2)
      pace_request
      uri = URI("#{BASE_URL}/#{@model}:generateContent?key=#{@api_key}")
      req = Net::HTTP::Post.new(uri, 'Content-Type' => 'application/json')
      req.body = { contents: [{ parts: [{ text: prompt }] }] }.to_json

      res = Net::HTTP.start(uri.hostname, uri.port, use_ssl: true, open_timeout: 8, read_timeout: 15) do |http|
        http.request(req)
      end

      handle_response(res, prompt, retries)
    rescue StandardError => e
      warn "[GeminiClient] Error: #{e.message}" if $VERBOSE
      nil
    end

    def handle_response(res, prompt, retries)
      if res.code == '429' && retries.positive?
        sleep(MIN_REQUEST_INTERVAL * 2)
        return post_generate(prompt, retries - 1)
      end
      return nil unless res.is_a?(Net::HTTPSuccess)

      data = JSON.parse(res.body)
      data.dig('candidates', 0, 'content', 'parts', 0, 'text')
    end

    def parse_json_response(text)
      return nil if text.nil? || text.strip.empty?

      cleaned = text.gsub(/```json\s*|\s*```/, '').strip
      JSON.parse(cleaned)
    rescue JSON::ParserError
      nil
    end
  end
end
