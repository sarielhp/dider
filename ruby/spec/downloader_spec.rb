# frozen_string_literal: true

require 'spec_helper'
require 'bibtex'
require 'tmpdir'
require 'dider/pdf_resolver'
require 'dider/downloader'

RSpec.describe Dider::PdfResolver do
  describe '.resolve' do
    it 'resolves arXiv URL from eprint field' do
      entry = BibTeX::Entry.new
      entry.key = 'test1'
      entry.eprint = '1411.2738'
      expect(described_class.resolve(entry)).to eq('https://arxiv.org/pdf/1411.2738.pdf')
    end

    it 'resolves arXiv URL from url field' do
      entry = BibTeX::Entry.new
      entry.key = 'test2'
      entry.url = 'https://arxiv.org/abs/2104.12345'
      expect(described_class.resolve(entry)).to eq('https://arxiv.org/pdf/2104.12345.pdf')
    end

    it 'resolves direct PDF url' do
      entry = BibTeX::Entry.new
      entry.key = 'test3'
      entry.url = 'https://example.org/paper.pdf'
      expect(described_class.resolve(entry)).to eq('https://example.org/paper.pdf')
    end

    it 'returns nil if no source is available' do
      entry = BibTeX::Entry.new
      entry.key = 'test4'
      entry.title = 'A paper without metadata'
      expect(described_class.resolve(entry)).to be_nil
    end
  end
end

RSpec.describe Dider::Downloader do
  let(:tmp_dir) { Dir.mktmpdir }

  after do
    FileUtils.rm_rf(tmp_dir)
  end

  describe '#download' do
    it 'skips already existing valid PDF files' do
      pdf_file = File.join(tmp_dir, 'existing_paper.pdf')
      File.binwrite(pdf_file, "%PDF-1.4 test dummy content#{' ' * 2000}")

      bib = BibTeX::Bibliography.new
      entry = BibTeX::Entry.new
      entry.key = 'existing_paper'
      entry.eprint = '1411.2738'
      bib << entry

      downloader = described_class.new(bib, tmp_dir)
      stats = downloader.download

      expect(stats[:existing]).to eq(1)
      expect(stats[:downloaded]).to eq(0)
    end
  end
end
