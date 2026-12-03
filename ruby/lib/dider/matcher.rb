# frozen_string_literal: true

require 'fuzzystringmatch'
require 'latex/decode'

module Dider
  class Matcher
    DEFAULT_THRESHOLD = 0.82

    def self.score(entry, candidate)
      new.score(entry, candidate)
    end

    def self.match?(entry, candidate, threshold: DEFAULT_THRESHOLD)
      score(entry, candidate) >= threshold
    end

    def initialize
      @jarow = FuzzyStringMatch::JaroWinkler.create(:pure)
    end

    def score(entry, candidate)
      # 1. Check DOIs if both present
      doi_score = check_doi(entry, candidate)
      return doi_score if doi_score

      # 2. Title similarity is primary component
      title_sim = compute_title_similarity(entry, candidate)
      return 0.0 if title_sim < 0.60

      # 3. Author surname agreement
      author_sim = compute_author_similarity(entry, candidate)

      # 4. Year proximity
      year_sim = compute_year_similarity(entry, candidate)

      weighted_score(title_sim, author_sim, year_sim)
    end

    private

    def check_doi(entry, candidate)
      return nil unless entry.has_field?(:doi) && candidate.doi

      e_doi = clean_doi(entry.doi.to_s)
      c_doi = clean_doi(candidate.doi)

      if e_doi == c_doi
        1.0
      elsif !e_doi.empty? && !c_doi.empty? && !e_doi.include?('arxiv') && !c_doi.include?('arxiv')
        0.0
      end
    end

    def compute_title_similarity(entry, candidate)
      return 0.0 unless entry.has_field?(:title) && candidate.title

      norm_entry = normalize_text(entry.title.to_s)
      norm_cand = normalize_text(candidate.title)

      return 1.0 if norm_entry == norm_cand
      return 0.0 if norm_entry.empty? || norm_cand.empty?

      @jarow.getDistance(norm_entry, norm_cand)
    end

    def compute_author_similarity(entry, candidate)
      return 0.7 if !entry.has_field?(:author) || candidate.authors.empty?

      entry_lastnames = extract_lastnames(entry.author.to_s)
      cand_lastnames = candidate.authors.flat_map { |a| extract_lastnames(a) }

      overlap = entry_lastnames & cand_lastnames
      return 1.0 if overlap.any?

      first_e = entry_lastnames.first
      first_c = cand_lastnames.first
      return 0.85 if first_e && first_c && @jarow.getDistance(first_e, first_c) >= 0.85

      0.2
    end

    def compute_year_similarity(entry, candidate)
      return 0.8 if !entry.has_field?(:year) || candidate.year.nil?

      y1 = entry.year.to_s[/\d{4}/]&.to_i
      y2 = candidate.year[/\d{4}/]&.to_i
      return 0.8 unless y1 && y2

      diff = (y1 - y2).abs
      case diff
      when 0 then 1.0
      when 1 then 0.9
      when 2 then 0.7
      else 0.4
      end
    end

    def weighted_score(title_sim, author_sim, year_sim)
      (title_sim * 0.65) + (author_sim * 0.20) + (year_sim * 0.15)
    end

    def normalize_text(str)
      decoded = safe_decode(str)
      decoded.downcase.gsub(/[^\p{Alnum}\s]/, ' ').gsub(/\s+/, ' ').strip
    end

    def extract_lastnames(authors_str)
      decoded = safe_decode(authors_str)
      parts = decoded.split(/\s+(?:and|&)\s+/i)
      parts.map do |part|
        clean = part.gsub(/[^\p{Alnum}\s-]/, '').strip
        clean.include?(',') ? clean.split(',').first.strip.downcase : clean.split.last&.downcase
      end.compact
    end

    def safe_decode(str)
      return '' if str.nil?

      clean = str.to_s.dup.force_encoding('UTF-8').scrub
      LaTeX.decode(clean)
    rescue StandardError
      str.to_s
    end

    def clean_doi(doi)
      doi.to_s.downcase.sub(%r{\Ahttps?://(dx\.)?doi\.org/}, '').strip
    end
  end
end
