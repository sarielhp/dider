#!/usr/bin/env bash
set -e
DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$DIR"
echo "Running RuboCop..."
bundle exec rubocop "$@"
echo "Check passed."
