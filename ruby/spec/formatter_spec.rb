# frozen_string_literal: true

require 'spec_helper'
require 'dider/formatter'

RSpec.describe Dider::Formatter do
  describe '.format_entry' do
    let(:entry) do
      e = BibTeX::Entry.new
      e.type = :article
      e.key = 'ABP90'
      e.title = 'An optimal algorithm for the boundary of a cell in a union of rays'
      e.author = 'Alevizos and J. D. Boissonnat and F. P. Preparata'
      e.journal = 'Algorithmica'
      e.year = 1990
      e.volume = 5
      e.pages = '573--590'
      e
    end

    it 'aligns equal signs strictly at column 15 (0-indexed)' do
      formatted = described_class.format_entry(entry)
      formatted.each_line do |line|
        next unless line.include?('=')

        expect(line.index('=')).to eq(15)
      end
    end

    it 'orders fields canonically: author, title, year, venue, volume, pages' do
      formatted = described_class.format_entry(entry)
      field_lines = formatted.lines.select { |l| l.include?('=') }
      field_names = field_lines.map { |l| l.split('=').first.strip }

      expect(field_names).to eq(%w[author title year journal volume pages])
    end

    it 'formats integers without braces' do
      formatted = described_class.format_entry(entry)
      expect(formatted).to match(/  year\s+= 1990,/)
      expect(formatted).to match(/  volume\s+= 5,/)
    end

    it 'formats unquoted macros without braces' do
      entry.journal = BibTeX::Value.new(:DCG)
      formatted = described_class.format_entry(entry)
      expect(formatted).to match(/  journal\s+= DCG,/)
    end

    it 'wraps long lines with 18-space continuation indentation' do
      formatted = described_class.format_entry(entry)
      lines = formatted.lines
      continuation = lines.find { |l| l.include?('of rays') }

      expect(continuation).not_to be_nil
      expect(continuation).to start_with(' ' * 18)
    end

    it 'omits trailing comma on the last field' do
      formatted = described_class.format_entry(entry)
      last_field_line = formatted.lines[-2].strip
      expect(last_field_line).to eq('pages        = {573--590}')
      expect(last_field_line).not_to end_with(',')
    end
  end

  describe '.format (bibliography)' do
    it 'formats multiple entries and preserves strings' do
      bib = BibTeX.parse(<<~BIB)
        @string{DCG = {Discrete & Computational Geometry}}
        @article{art1,
          author = {Author One},
          title = {Title One},
          year = {2020},
          journal = DCG
        }
      BIB

      formatted = described_class.format(bib)
      expect(formatted).to include('@string{DCG = {Discrete & Computational Geometry}}')
      expect(formatted).to include('@article{art1,')
      expect(formatted).to match(/  journal\s+= DCG/)
    end
  end
end
