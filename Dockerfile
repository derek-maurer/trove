# syntax=docker/dockerfile:1
# Trove Hub — single-binary Rust server (web client + vault storage).
FROM rust:1.101-slim-bookworm AS builder
WORKDIR /src
COPY Cargo.toml Cargo.lock ./
COPY core ./core
COPY hub ./hub
COPY design/app-icon.svg ./design/app-icon.svg
RUN cargo build --release -p trove-hub --locked

FROM debian:bookworm-slim AS runtime
RUN apt-get update \
    && apt-get install -y --no-install-recommends ca-certificates curl \
    && rm -rf /var/lib/apt/lists/* \
    && useradd --system --create-home --uid 10001 trove \
    && mkdir -p /data \
    && chown -R trove:trove /data
COPY --from=builder /src/target/release/trove-hub /usr/local/bin/trove-hub
USER trove
ENV TROVE_DATA_DIR=/data \
    TROVE_BIND=0.0.0.0 \
    TROVE_PORT=8080
VOLUME ["/data"]
EXPOSE 8080
HEALTHCHECK --interval=15s --timeout=3s --start-period=10s --retries=5 \
    CMD curl -fsS http://127.0.0.1:8080/api/health || exit 1
ENTRYPOINT ["/usr/local/bin/trove-hub"]
