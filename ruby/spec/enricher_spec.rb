# frozen_string_literal: true

require 'spec_helper'
require 'bibtex'
require 'dider/enricher'

RSpec.describe Dider::Enricher do
  it 'enriches an entry with DOI and pages when matched' do
    bib = BibTeX::Bibliography.new
    entry = BibTeX::Entry.new(
      type: :article,
      key: 'testkey',
      title: 'Approximation Algorithms for Geometric Intersection Graphs',
      author: 'Sariel Har-Peled and Everett Yang',
      year: '2022'
    )
    bib << entry

    cand = Dider::Resolvers::Candidate.new(
      source: :dblp,
      title: 'Approximation Algorithms for Geometric Intersection Graphs',
      authors: ['Sariel Har-Peled', 'Everett Yang'],
      year: '2022',
      doi: '10.4230/LIPICS.SOCG.2022.47',
      pages: '47:1-47:13',
      volume: '224'
    )

    enricher = described_class.new(bib, threads: 1)
    allow(enricher).to receive(:query_resolvers).and_return([cand])

    enricher.enrich

    expect(entry.has_field?(:doi)).to be true
    expect(entry.doi.to_s).to eq('10.4230/LIPICS.SOCG.2022.47')
    expect(entry.volume.to_s).to eq('224')
  end
end
