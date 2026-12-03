# frozen_string_literal: true

require_relative 'lib/dider/version'

Gem::Specification.new do |spec|
  spec.name          = 'dider'
  spec.version       = Dider::VERSION
  spec.authors       = ['Sariel Har-Peled']
  spec.email         = ['sariel@illinois.edu']

  spec.summary       = 'dider: fast, deterministic BibTeX manager, formatter, enricher, and downloader.'
  spec.description   = 'Parse, normalize, format keys deterministically, enrich metadata, ' \
                       'download PDFs, and merge bib files.'
  spec.homepage      = 'https://github.com/sarielhp/dider'
  spec.required_ruby_version = '>= 3.0.0'

  spec.metadata['allowed_push_host'] = "TODO: Set to your gem server 'https://example.com'"

  spec.metadata['homepage_uri'] = spec.homepage
  spec.metadata['source_code_uri'] = 'https://github.com/sarielhp/dider'
  spec.metadata['rubygems_mfa_required'] = 'true'

  spec.files = Dir.chdir(File.expand_path(__dir__)) do
    `git ls-files -z`.split("\x0").reject do |f|
      (f == __FILE__) || f.match(%r{\A(?:(?:test|spec|features)/|\.(?:git|travis|circleci)|appveyor)})
    end
  end
  spec.bindir        = 'exe'
  spec.executables   = spec.files.grep(%r{\Aexe/}) { |f| File.basename(f) }
  spec.require_paths = ['lib']

  # Core dependencies
  spec.add_dependency 'bibtex-ruby', '~> 6.2'
  spec.add_dependency 'colorize', '~> 1.1'
  spec.add_dependency 'fuzzy-string-match', '~> 1.0'
  spec.add_dependency 'latex-decode', '~> 0.4'
  spec.add_dependency 'tty-prompt', '~> 0.23'
  spec.add_dependency 'tty-table', '~> 0.12'

  # Development dependencies
  spec.add_development_dependency 'rspec', '~> 3.13'
  spec.add_development_dependency 'rubocop', '~> 1.60'
end
