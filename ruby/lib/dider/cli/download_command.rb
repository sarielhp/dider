# frozen_string_literal: true

require 'bibtex'
require 'optparse'
require_relative '../downloader'

module Dider
  class CLI
    class DownloadCommand
      def run(args)
        options = parse_options(args)
        file_path = args.shift
        target_dir = args.shift

        if file_path.nil? || target_dir.nil?
          puts 'Usage: dider download <file.bib> <target_dir> [options]'
          exit 1
        end

        unless File.exist?(file_path)
          puts "Error: File '#{file_path}' does not exist."
          exit 1
        end

        puts "Loading #{file_path}..."
        bib = BibTeX.open(file_path)
        entries_count = bib.data.grep(BibTeX::Entry).size
        puts "Found #{entries_count} entries. Starting download into #{target_dir}..."

        Downloader.download(
          bib,
          target_dir,
          threads: options[:threads],
          timeout: options[:timeout],
          overwrite: options[:overwrite]
        )
      end

      private

      def parse_options(args)
        options = { threads: 5, timeout: 25, overwrite: false }
        parser = OptionParser.new do |opts|
          opts.banner = 'Usage: dider download <file.bib> <target_dir> [options]'
          opts.on('-t', '--threads N', Integer, 'Download worker threads (default: 5)') { |v| options[:threads] = v }
          opts.on('--timeout N', Integer, 'Network timeout in seconds (default: 25)') { |v| options[:timeout] = v }
          opts.on('-f', '--overwrite', 'Overwrite already downloaded files') { options[:overwrite] = true }
        end
        parser.parse!(args)
        options
      end
    end
  end
end
