# frozen_string_literal: true

require 'fileutils'
require 'net/http'
require 'uri'
require_relative 'pdf_resolver'

module Dider
  class Downloader
    DEFAULT_THREADS = 5
    DEFAULT_TIMEOUT = 25

    def self.download(bib, target_dir, **)
      new(bib, target_dir, **).download
    end

    def initialize(bib, target_dir, **options)
      @bib = bib
      @target_dir = target_dir
      @threads = [options.fetch(:threads, DEFAULT_THREADS).to_i, 1].max
      @timeout = options.fetch(:timeout, DEFAULT_TIMEOUT).to_i
      @overwrite = options.fetch(:overwrite, false)
      @stats = { total: 0, downloaded: 0, existing: 0, failed: 0 }
      @mutex = Mutex.new
    end

    def download
      FileUtils.mkdir_p(@target_dir)
      entries = @bib.data.grep(BibTeX::Entry)
      @stats[:total] = entries.size
      return @stats if entries.empty?

      process_queue(entries)
      print_summary
      @stats
    end

    private

    def process_queue(entries)
      queue = Queue.new
      entries.each { |e| queue << e }

      workers = Array.new(@threads) do
        Thread.new do
          until queue.empty?
            entry = begin
              queue.pop(true)
            rescue StandardError
              nil
            end
            break unless entry

            download_entry(entry)
          end
        end
      end
      workers.each(&:join)
    end

    def download_entry(entry)
      dest_path = File.join(@target_dir, "#{sanitize_filename(entry.key)}.pdf")

      if File.exist?(dest_path) && File.size(dest_path) > 1024 && !@overwrite
        record_stat(:existing, "[EXISTS] #{entry.key} -> #{dest_path}")
        return
      end

      url = PdfResolver.resolve(entry)
      unless url
        record_stat(:failed, "[NOT FOUND] #{entry.key} (No PDF URL found)")
        return
      end

      download_file(entry.key, url, dest_path)
    end

    def download_file(key, url, dest_path)
      temp_path = "#{dest_path}.part"
      success = fetch_to_file(url, temp_path)

      if success && valid_pdf?(temp_path)
        FileUtils.mv(temp_path, dest_path)
        size_str = format_size(File.size(dest_path))
        record_stat(:downloaded, "[DOWNLOADED] #{key} -> #{dest_path} (#{size_str})")
      else
        FileUtils.rm_f(temp_path)
        record_stat(:failed, "[FAILED] #{key} (Not a valid PDF or access denied)")
      end
    end

    def fetch_to_file(url, target_file, max_redirects = 5)
      current = url
      max_redirects.times do
        uri = begin
          URI(current)
        rescue StandardError
          nil
        end
        return false unless uri

        res = request_http(uri)
        if res.is_a?(Net::HTTPRedirection) && res['location']
          current = URI.join(current, res['location']).to_s
        elsif res.is_a?(Net::HTTPSuccess)
          File.binwrite(target_file, res.body)
          return true
        else
          return false
        end
      end
      false
    rescue StandardError
      false
    end

    def request_http(uri)
      http = Net::HTTP.new(uri.host, uri.port)
      http.use_ssl = (uri.scheme == 'https')
      http.open_timeout = @timeout
      http.read_timeout = @timeout

      req = Net::HTTP::Get.new(uri)
      req['User-Agent'] = PdfResolver::USER_AGENT
      req['Accept'] = 'application/pdf,text/html,*/*'
      http.request(req)
    end

    def valid_pdf?(path)
      return false unless File.exist?(path) && File.size(path) >= 4

      File.binread(path, 4) == '%PDF'
    end

    def sanitize_filename(key)
      key.to_s.gsub(/[^0-9A-Za-z.\-_]/, '_')
    end

    def format_size(bytes)
      if bytes >= 1024 * 1024
        "#{format('%.1f', bytes.to_f / (1024 * 1024))} MB"
      else
        "#{format('%.1f', bytes.to_f / 1024)} KB"
      end
    end

    def record_stat(type, message)
      @mutex.synchronize do
        @stats[type] += 1
        puts "  #{message}"
      end
    end

    def print_summary
      puts "\nDownload complete:"
      puts "  Total entries: #{@stats[:total]}"
      puts "  Downloaded:    #{@stats[:downloaded]}"
      puts "  Already exist: #{@stats[:existing]}"
      puts "  Failed/Denied: #{@stats[:failed]}"
    end
  end
end
