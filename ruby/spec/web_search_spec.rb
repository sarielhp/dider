# frozen_string_literal: true

require 'spec_helper'
require 'dider/web_search'

RSpec.describe Dider::WebSearch do
  subject(:searcher) { described_class.new }

  describe '#extract_dois' do
    it 'extracts clean DOIs from raw text' do
      text = 'Check out this paper: https://doi.org/10.1145/800135.804414; and 10.1137/0215023.'
      dois = searcher.send(:extract_dois, text)
      expect(dois).to include('10.1145/800135.804414', '10.1137/0215023')
    end

    it 'returns empty array when no DOIs exist' do
      expect(searcher.send(:extract_dois, 'no DOIs here')).to eq([])
    end
  end

  describe '#extract_academic_links' do
    it 'filters for known academic publisher domains' do
      text = 'Visit https://dl.acm.org/doi/10.1145/800135.804414 and https://example.com'
      urls = searcher.send(:extract_academic_links, text)
      expect(urls).to include('https://dl.acm.org/doi/10.1145/800135.804414')
      expect(urls).not_to include('https://example.com')
    end
  end
end
