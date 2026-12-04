PYTHON ?= python3
PYTHON_BIN ?= $(PYTHON)

.PHONY: all configure configure_ci release portable debug test test_release test_debug test-core test-fts check benchmark set_duckdb_tag set_duckdb_version output_distribution_matrix
all: release

configure:
	$(PYTHON_BIN) scripts/community_build.py configure --python "$(PYTHON_BIN)"

configure_ci:
ifneq ($(filter wasm_eh wasm_threads,$(DUCKDB_PLATFORM)),)
	$(PYTHON_BIN) scripts/build_wasm.py configure
else
	$(PYTHON_BIN) scripts/community_build.py configure --community --python "$(PYTHON_BIN)"
endif

.PHONY: wasm_eh wasm_threads
wasm_eh wasm_threads:
	$(PYTHON_BIN) scripts/build_wasm.py $@

release:
	$(PYTHON_BIN) scripts/community_build.py build --profile release --python "$(PYTHON_BIN)"

portable:
	$(PYTHON_BIN) scripts/community_build.py build --profile release --portable --python "$(PYTHON_BIN)"

debug:
	$(PYTHON_BIN) scripts/community_build.py build --profile debug --python "$(PYTHON_BIN)"

test test_release:
	$(PYTHON_BIN) scripts/community_build.py test --profile release --python "$(PYTHON_BIN)"

test_debug:
	$(PYTHON_BIN) scripts/community_build.py test --profile debug --python "$(PYTHON_BIN)"

test-core:
	cargo test --locked --no-default-features

test-fts:
	$(PYTHON_BIN) scripts/community_build.py test --profile release --fts --python "$(PYTHON_BIN)"

check:
	cargo fmt --check
	cargo clippy --locked --all-targets -- -D warnings

benchmark:
	$(PYTHON_BIN) scripts/community_build.py benchmark --python "$(PYTHON_BIN)"

# Upstream supplies the engine version for its native catalog builds.
set_duckdb_tag set_duckdb_version:
	$(PYTHON_BIN) scripts/community_build.py engine-info

output_distribution_matrix:
	$(PYTHON_BIN) scripts/community_build.py distribution-matrix
