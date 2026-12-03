# frozen_string_literal: true

require 'colorize'
require_relative 'config'
require_relative 'fetcher'
require_relative 'gemini_client'
require_relative 'matcher'
require_relative 'normalizer'
require_relative 'web_search'
require_relative 'resolvers/dblp'
require_relative 'resolvers/crossref'
require_relative 'resolvers/arxiv'
require_relative 'resolvers/openalex'

module Dider
  class Enricher
    RESOLVER_MAP = {
      dblp: Resolvers::Dblp,
      crossref: Resolvers::Crossref,
      arxiv: Resolvers::Arxiv,
      openalex: Resolvers::OpenAlex
    }.freeze

    DEFAULT_SOURCES = %i[dblp crossref arxiv openalex].freeze

    def self.enrich(bib, shortcuts = nil, **)
      new(bib, shortcuts, **).enrich
    end

    def initialize(bib, shortcuts = nil, **options)
      @bib = bib
      @shortcuts = shortcuts
      @sources = (options[:sources] || DEFAULT_SOURCES).map(&:to_sym)
      @thread_count = [options.fetch(:threads, 5).to_i, 1].max
      @overwrite = options.fetch(:overwrite, false)
      @min_score = options.fetch(:min_score, 0.82)
      @enable_web_search = options.fetch(:web_search, Config.web_search_enabled?)
      @enable_ai = options.fetch(:ai, Config.ai_enabled?)
      @web_search = WebSearch.new if @enable_web_search
      @gemini = GeminiClient.new if @enable_ai
      @mutex = Mutex.new
      @stats = { total: 0, enriched: 0, added_doi: 0, added_fields: 0 }
    end

    def enrich
      entries = @bib.data.grep(BibTeX::Entry)
      @stats[:total] = entries.size
      return @bib if entries.empty?

      process_entries_parallel(entries)
      print_summary
      @bib
    end

    private

    def process_entries_parallel(entries)
      queue = Queue.new
      entries.each { |e| queue << e }

      workers = Array.new(@thread_count) do
        Thread.new do
          until queue.empty?
            entry = begin
              queue.pop(true)
            rescue ThreadError
              nil
            end
            enrich_entry(entry) if entry
          end
        end
      end
      workers.each(&:join)
    end

    def enrich_entry(entry)
      return unless needs_enrichment?(entry)

      changes, best_cand, best_score = run_tier1(entry)
      changes.concat(enrich_from_doi_ground_truth(entry)) if entry.has_field?(:doi)

      if !entry.has_field?(:doi) && @enable_web_search
        w_changes, best_cand = run_tier2(entry)
        changes.concat(w_changes)
        best_score = 0.90 if best_cand
      end

      if !entry.has_field?(:doi) && @enable_ai && @gemini&.available?
        a_changes, best_cand = run_tier3(entry)
        changes.concat(a_changes)
        best_score = 0.95 if best_cand
      end

      finalize_entry_log(entry, best_cand, best_score, changes)
    end

    def run_tier1(entry)
      changes = []
      ranked = find_matching_candidates(entry)
      best_cand, best_score = ranked.first

      candidates = ranked.map(&:first)
      candidates.each { |cand| changes.concat(apply_candidate(entry, cand)) }
      [changes, best_cand, best_score]
    end

    def run_tier2(entry)
      changes = []
      web_cand = search_web_candidate(entry)
      if web_cand
        changes.concat(apply_candidate(entry, web_cand))
        changes.concat(enrich_from_doi_ground_truth(entry))
      end
      [changes, web_cand]
    end

    def run_tier3(entry)
      changes = []
      ai_cand = resolve_ai_candidate(entry)
      if ai_cand
        changes.concat(apply_candidate(entry, ai_cand))
        changes.concat(enrich_from_doi_ground_truth(entry))
      end
      [changes, ai_cand]
    end

    def finalize_entry_log(entry, best_cand, best_score, changes)
      changes.uniq!
      source = best_cand ? best_cand.source : :doi
      score = best_score || 1.0
      log_enrichment(entry.key, source, score, changes) if changes.any?
    end

    def needs_enrichment?(entry)
      return true if @overwrite

      !entry.has_field?(:doi) || !entry.has_field?(:url) ||
        !entry.has_field?(:pages) || !entry.has_field?(:volume)
    end

    def find_matching_candidates(entry)
      candidates = query_resolvers(entry)
      candidates.map { |c| [c, Matcher.score(entry, c)] }
                .select { |_, score| score >= @min_score }
                .sort_by { |_, score| -score }
    end

    def query_resolvers(entry)
      threads = @sources.filter_map do |s|
        resolver_class = RESOLVER_MAP[s]
        next unless resolver_class

        Thread.new { resolver_class.new.resolve(entry) }
      end

      threads.flat_map do |t|
        t.value || []
      rescue StandardError
        []
      end
    end

    def search_web_candidate(entry)
      return nil unless entry.has_field?(:title)

      title = entry.title.to_s
      author = entry.has_field?(:author) ? entry.author.to_s.split(/\s+(?:and|&)\s+/i)&.first : nil
      dois = @web_search.find_dois(title, author)

      dois.each do |candidate_doi|
        canonical = Fetcher.fetch_doi(candidate_doi)
        next unless canonical

        cand = candidate_from_canonical(candidate_doi, canonical, :websearch)
        return cand if Matcher.score(entry, cand) >= @min_score
      end
      nil
    end

    def resolve_ai_candidate(entry)
      return nil unless entry.has_field?(:title)

      author = entry.has_field?(:author) ? entry.author.to_s : nil
      year = entry.has_field?(:year) ? entry.year.to_s : nil
      info = @gemini.resolve_working_title(entry.title.to_s, author, year)
      return nil unless info && info['published_title']

      lookup_published_candidate(entry, info)
    end

    def lookup_published_candidate(entry, info)
      temp_entry = entry.dup
      temp_entry.title = info['published_title']
      temp_entry.year = info['year'] if info['year']

      matching = find_matching_candidates(temp_entry)
      best = matching.first&.first
      if best
        best.source = :gemini
        return best
      end

      verify_ai_doi(info['doi'])
    end

    def verify_ai_doi(doi)
      return nil unless doi

      clean = doi.to_s.sub(%r{\Ahttps?://(dx\.)?doi\.org/}, '').strip
      canonical = Fetcher.fetch_doi(clean)
      return nil unless canonical

      candidate_from_canonical(clean, canonical, :gemini)
    end

    def candidate_from_canonical(doi, canonical, source)
      Resolvers::Candidate.new(
        source: source,
        title: canonical[:title]&.to_s,
        authors: canonical[:author] ? [canonical[:author].to_s] : [],
        year: canonical[:year]&.to_s,
        doi: doi,
        url: canonical[:url]&.to_s,
        pages: canonical[:pages]&.to_s,
        volume: canonical[:volume]&.to_s,
        publisher: canonical[:publisher]&.to_s,
        journal: canonical[:journal]&.to_s,
        booktitle: canonical[:booktitle]&.to_s
      )
    end

    def enrich_from_doi_ground_truth(entry)
      clean_doi = entry.doi.to_s.sub(%r{\Ahttps?://(dx\.)?doi\.org/}, '').strip
      canonical = Fetcher.fetch_doi(clean_doi)
      return [] unless canonical

      cand = candidate_from_canonical(clean_doi, canonical, :doi2bib)
      apply_candidate(entry, cand)
    end

    def apply_candidate(entry, cand)
      changes = []
      @mutex.synchronize do
        changes = merge_fields(entry, cand)
        if changes.any?
          @stats[:enriched] += 1
          @stats[:added_doi] += 1 if changes.include?(:doi)
          @stats[:added_fields] += changes.size
          Normalizer.normalize(entry, @shortcuts) if @shortcuts
        end
      end
      changes
    end

    def merge_fields(entry, cand)
      changes = []
      field_map = {
        doi: cand.doi,
        url: cand.url,
        pages: normalize_pages(cand.pages),
        volume: cand.volume,
        publisher: cand.publisher,
        journal: cand.journal,
        booktitle: cand.booktitle
      }

      field_map.each do |field, val|
        next if val.nil? || val.to_s.strip.empty?
        next if entry.has_field?(field) && !@overwrite

        clean_str = val.to_s.dup.force_encoding('UTF-8').scrub.strip
        entry[field] = clean_str
        changes << field
      end
      changes
    end

    def normalize_pages(pages)
      return nil unless pages

      str = pages.to_s.dup.force_encoding('UTF-8').scrub.strip.gsub(/[\u2013\u2014]/, '--')
      str.include?('--') ? str : str.sub(/(\d+)\s*-\s*(\d+)/, '\1--\2')
    end

    def log_enrichment(key, source, score, changes)
      pct = (score * 100).round(1)
      fields_str = changes.map { |f| "+#{f}".green }.join(' ')
      puts "  [#{source.to_s.upcase.cyan}] #{key.to_s.bold} (#{pct}% match): #{fields_str}"
    end

    def print_summary
      puts "\nEnrichment complete:"
      puts "  Total entries: #{@stats[:total]}"
      puts "  Enriched entries: #{@stats[:enriched].to_s.green}"
      puts "  DOIs added/updated: #{@stats[:added_doi].to_s.green}"
      puts "  Total fields added: #{@stats[:added_fields].to_s.green}\n"
    end
  end
end
