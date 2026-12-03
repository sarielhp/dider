# frozen_string_literal: true

require 'spec_helper'
require 'bibtex'
require 'dider/matcher'
require 'dider/resolvers/candidate'

RSpec.describe Dider::Matcher do
  let(:entry) do
    BibTeX::Entry.new(
      type: :article,
      key: 'testkey',
      title: 'Approximation Algorithms for Geometric Intersection Graphs',
      author: 'Sariel Har-Peled and Everett Yang',
      year: '2022'
    )
  end

  it 'returns 1.0 when DOIs match exactly' do
    entry.doi = '10.4230/LIPICS.SOCG.2022.47'
    candidate = Dider::Resolvers::Candidate.new(
      source: :dblp,
      title: 'Different Title',
      doi: '10.4230/lipics.socg.2022.47'
    )
    expect(described_class.score(entry, candidate)).to eq(1.0)
    expect(described_class.match?(entry, candidate)).to be true
  end

  it 'returns 0.0 when publisher DOIs disagree' do
    entry.doi = '10.1007/s00454-023-00564-3'
    candidate = Dider::Resolvers::Candidate.new(
      source: :crossref,
      title: entry.title.to_s,
      doi: '10.1145/12345.67890'
    )
    expect(described_class.score(entry, candidate)).to eq(0.0)
    expect(described_class.match?(entry, candidate)).to be false
  end

  it 'matches candidates with high title and author similarity' do
    candidate = Dider::Resolvers::Candidate.new(
      source: :dblp,
      title: 'Approximation Algorithms for Geometric Intersection Graphs.',
      authors: ['Sariel Har-Peled', 'Everett Yang'],
      year: '2022',
      doi: '10.4230/LIPICS.SOCG.2022.47'
    )
    score = described_class.score(entry, candidate)
    expect(score).to be > 0.90
    expect(described_class.match?(entry, candidate)).to be true
  end

  it 'rejects completely unrelated papers' do
    candidate = Dider::Resolvers::Candidate.new(
      source: :crossref,
      title: 'Quantum Computing with Neutral Atoms',
      authors: ['M. Saffman'],
      year: '2016'
    )
    expect(described_class.match?(entry, candidate)).to be false
  end
end
