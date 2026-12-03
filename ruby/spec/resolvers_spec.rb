# frozen_string_literal: true

require 'spec_helper'
require 'bibtex'
require 'dider/resolvers/dblp'
require 'dider/resolvers/crossref'
require 'dider/resolvers/arxiv'
require 'dider/resolvers/openalex'

RSpec.describe 'Resolvers' do
  let(:entry) do
    BibTeX::Entry.new(
      type: :article,
      key: 'test',
      title: 'Range Searching in Categorical Data',
      author: 'Pankaj K. Agarwal',
      year: '2010'
    )
  end

  describe Dider::Resolvers::Dblp do
    it 'parses DBLP JSON responses and strips disambiguation numbers' do
      json_body = {
        result: {
          hits: {
            hit: [{
              info: {
                title: 'Range Searching in Categorical Data.',
                authors: { author: [{ text: 'Pankaj K. Agarwal 0001' }] },
                year: '2010',
                venue: 'Algorithmica',
                type: 'Journal Articles',
                doi: '10.1007/s00453-010-9421-4'
              }
            }]
          }
        }
      }.to_json

      resolver = described_class.new
      allow(resolver).to receive(:http_get).and_return(json_body)

      candidates = resolver.resolve(entry)
      expect(candidates.size).to eq(1)

      cand = candidates.first
      expect(cand.source).to eq(:dblp)
      expect(cand.title).to eq('Range Searching in Categorical Data')
      expect(cand.authors).to eq(['Pankaj K. Agarwal'])
      expect(cand.doi).to eq('10.1007/s00453-010-9421-4')
      expect(cand.journal).to eq('Algorithmica')
    end
  end

  describe Dider::Resolvers::Crossref do
    it 'parses Crossref JSON query responses' do
      json_body = {
        message: {
          items: [{
            title: ['Range Searching in Categorical Data'],
            author: [{ given: 'Pankaj K.', family: 'Agarwal' }],
            'published-print' => { 'date-parts' => [[2010]] },
            'container-title' => ['Algorithmica'],
            type: 'journal-article',
            DOI: '10.1007/s00453-010-9421-4'
          }]
        }
      }.to_json

      resolver = described_class.new
      allow(resolver).to receive(:http_get).and_return(json_body)

      candidates = resolver.resolve(entry)
      expect(candidates.size).to eq(1)

      cand = candidates.first
      expect(cand.source).to eq(:crossref)
      expect(cand.title).to eq('Range Searching in Categorical Data')
      expect(cand.doi).to eq('10.1007/s00453-010-9421-4')
    end
  end

  describe Dider::Resolvers::Arxiv do
    it 'extracts arXiv ID and mints official DOI' do
      arxiv_entry = BibTeX::Entry.new(
        type: :article,
        key: 'test',
        title: 'Quantum Advantage',
        eprint: '2401.12345'
      )

      atom_body = <<~XML
        <feed xmlns="http://www.w3.org/2005/Atom">
          <entry>
            <id>http://arxiv.org/abs/2401.12345v1</id>
            <title>Quantum Advantage</title>
            <published>2024-01-20T00:00:00Z</published>
            <author><name>Jane Doe</name></author>
          </entry>
        </feed>
      XML

      resolver = described_class.new
      allow(resolver).to receive(:http_get).and_return(atom_body)

      candidates = resolver.resolve(arxiv_entry)
      expect(candidates.size).to eq(1)
      cand = candidates.first
      expect(cand.doi).to eq('10.48550/arXiv.2401.12345')
      expect(cand.year).to eq('2024')
    end
  end
end
