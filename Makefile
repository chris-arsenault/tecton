.PHONY: all build check ci format format-check install lint lint-fix test typecheck

all: ci

build:
	cargo build --locked --release

lint:
	cargo clippy --locked --all-targets -- -D warnings -W clippy::cognitive_complexity

lint-fix:
	cargo clippy --locked --all-targets --fix --allow-dirty --allow-staged

format:
	cargo fmt

format-check:
	cargo fmt -- --check

typecheck:
	cargo check --locked --all-targets

test:
	cargo test --locked

check: build
	./target/release/tecton check

install:
	cargo install --path . --locked --force

ci: format-check lint test check
