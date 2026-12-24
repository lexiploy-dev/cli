# Test image for security scanners: Rust toolchain, every crate vendored in the cargo cache and the
# project pre-built, so tests, clippy and rustfmt run with no network:
#   docker build -f .oss-scanner/Dockerfile -t oss-cli .
#   docker run --rm --network none oss-cli
# (The root Dockerfile is the product image built by the release workflow; this one is for testing only.)
FROM rust:1.92-bookworm

RUN rustup component add clippy rustfmt

WORKDIR /src
COPY . .
ENV CARGO_NET_OFFLINE=true
# Fetch with the network on, then build everything the test command needs.
RUN CARGO_NET_OFFLINE=false cargo fetch --locked \
    && cargo build --locked --all-targets \
    && cargo clippy --locked --all-targets -- -D warnings \
    && cargo test --locked --no-run

CMD ["sh", "-c", "cargo fmt --check && cargo clippy --locked --all-targets -- -D warnings && cargo test --locked"]
