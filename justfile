# CI sets this for every job. A local gate that does not deny warnings cannot
# reproduce a CI failure.
export RUSTFLAGS := "-D warnings"

# A full export for the recipes that need one: set MASTR_EXPORT, or put it at the default
# path (ignored by git).
export_zip := env("MASTR_EXPORT", "export/Gesamtdatenexport.zip")

# The export's XSDs (from the documentation zip on the download page) for `codegen`: set
# MASTR_XSD, or unpack them to the default path (ignored by git).
xsd_dir := env("MASTR_XSD", "export/xsd-26.2")

default: ci

# Everything CI gates on, runnable locally.
ci: test lint no-std deny msrv

# Missing tools, each with the command that installs it.
doctor:
    #!/usr/bin/env bash
    missing=0
    check() { if ! eval "$2" >/dev/null 2>&1; then echo "missing: $1 — install with: $3"; missing=1; fi; }
    check "Rust (stable)"         "cargo --version"                     "https://rustup.rs"
    check "Rust 1.85 (MSRV)"      "rustup run 1.85 cargo --version"     "rustup toolchain install 1.85"
    check "nightly (fuzzing)"     "rustup run nightly cargo --version"  "rustup toolchain install nightly"
    check "thumbv7em target"      "rustup target list --installed | grep -q thumbv7em-none-eabihf" "rustup target add thumbv7em-none-eabihf"
    check "cargo-deny"            "cargo deny --version"                "cargo install --locked cargo-deny"
    check "cargo-fuzz"            "cargo +nightly fuzz --version"       "cargo install --locked cargo-fuzz"
    check "zola (docs site)"      "zola --version"                      "https://www.getzola.org/documentation/getting-started/installation/"
    check "uv (open-MaStR oracle)" "uv --version"                       "https://docs.astral.sh/uv/"
    [ $missing = 0 ] && echo "all tools present"

test:
    cargo test --workspace --all-features

lint:
    cargo fmt --all -- --check
    cargo clippy --workspace --all-targets --all-features
    RUSTDOCFLAGS="-D warnings" cargo doc --no-deps --all-features

fmt:
    cargo fmt --all

# The value types build without std and without an allocator.
no-std:
    cargo build --no-default-features --target thumbv7em-none-eabihf
    cargo build --no-default-features --features serde --target thumbv7em-none-eabihf

deny:
    cargo deny check

# The declared minimum toolchain builds the library (tests need quick-xml's newer MSRV).
msrv:
    cargo +1.85 build -p mastr --all-features
    cargo +1.85 build -p mastr --no-default-features

# Fuzz each target (nightly + cargo-fuzz) for the given seconds; CI runs a minute each.
fuzz seconds="60":
    cd fuzz && for t in utf16 records archive values; do cargo +nightly fuzz run "$t" -- -max_total_time={{seconds}} -timeout=20 || exit 1; done

# Facts about every field of a full export (writes tests/fixtures/survey-*.json).
survey zip=export_zip:
    cargo xtask survey {{zip}}

# The typed records (src/records/generated.rs) from the XSDs and the committed survey.
codegen xsd=xsd_dir *flags="":
    cargo xtask codegen {{xsd}} {{flags}}

# Cut the pinned sample from a full export (writes tests/fixtures/).
sample zip=export_zip:
    cargo xtask sample {{zip}}

# Count every kind's records: from the file on all cores, then through a pipe.
count zip=export_zip:
    cargo run --release --example count -- {{zip}}
    cat {{zip}} | cargo run --release --example count -- -

# Compare per-kind record counts with open-MaStR (AGPL-3.0), run as a separate process.
oracle zip=export_zip:
    uv run --script oracle/open_mastr_counts.py {{zip}} > target/oracle-open-mastr.json
    cargo run --release --example count -- --json {{zip}} > target/oracle-mastr.json
    python3 oracle/compare.py target/oracle-mastr.json target/oracle-open-mastr.json

# The documentation site, served with live reload.
site:
    zola --root site serve

# The site built with its internal links checked, as the Pages workflow builds it.
site-build:
    zola --root site build
