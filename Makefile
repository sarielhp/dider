.PHONY: all build test lint gate medium full check ci snapshot commit bump install release

all: build

build:
	tools/build

test:
	tools/test

gate:
	tools/gate $(ARGS)

medium:
	tools/gate --medium

full:
	tools/gate --full

check:
	tools/check $(ARGS)

ci:
	tools/gate --full

lint:
	tools/lint

snapshot:
	tools/snapshot $(ARGS)

commit:
	tools/commit "$(msg)"

bump:
	tools/bump $(ARGS)

install:
	tools/install $(ARGS)

release:
	tools/release $(ARGS)
