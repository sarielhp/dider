# frozen_string_literal: true

require 'spec_helper'
require 'dider/gemini_client'

RSpec.describe Dider::GeminiClient do
  subject(:client) { described_class.new('fake-key', 'gemini-3.8-flash') }

  describe '#available?' do
    it 'returns true when an API key is present' do
      expect(client.available?).to be true
    end

    it 'returns false when no API key is present' do
      empty_client = described_class.new('')
      expect(empty_client.available?).to be false
    end
  end

  describe '#parse_json_response' do
    it 'cleans markdown fences and parses valid JSON' do
      raw = "```json\n{\"published_title\": \"Real Title\", \"year\": 1995}\n```"
      parsed = client.send(:parse_json_response, raw)
      expect(parsed).to eq({ 'published_title' => 'Real Title', 'year' => 1995 })
    end

    it 'returns nil for invalid JSON' do
      expect(client.send(:parse_json_response, 'Not JSON')).to be_nil
    end
  end
end
