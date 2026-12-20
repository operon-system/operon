# Multi-Stage Build for OperonRust CLI Gateway
FROM rust:1.99.1-alpine AS builder

RUN apk add --no-cache \
    musl-dev \
    pkgconfig \
    openssl-dev \
    ca-certificates \
    perl \
    make \
    cmake \
    git \
    curl \
    && update-ca-certificates

WORKDIR /usr/src/operon

# Copy entire Cargo workspace
COPY Cargo.toml Cargo.lock ./
COPY crates ./crates

WORKDIR /usr/src/operon

# Use sparse crates.io registry; opt in to CARGO_HTTP_CHECK_REVOKE=false only behind a TLS-inspecting proxy.
ARG CARGO_HTTP_CHECK_REVOKE=true
ENV CARGO_HTTP_CHECK_REVOKE=${CARGO_HTTP_CHECK_REVOKE}
ENV CARGO_NET_GIT_FETCH_WITH_CLI=true

RUN mkdir -p /root/.cargo && \
    printf '[registries.crates-io]\nprotocol = "sparse"\n[net]\ngit-fetch-with-cli = true\n' > /root/.cargo/config.toml && \
    if [ "${CARGO_HTTP_CHECK_REVOKE}" = "false" ]; then \
      printf '[http]\ncheck-revoke = false\n' >> /root/.cargo/config.toml; \
    fi

RUN --mount=type=cache,target=/usr/local/cargo/registry \
    --mount=type=cache,target=/usr/src/operon/target \
    cargo build --release --bin operon \
    && cp /usr/src/operon/target/release/operon /usr/local/bin/operon

# Production Minimal Runtime Stage
FROM alpine:3.20 AS runtime

RUN apk add --no-cache \
    ca-certificates \
    libssl3 \
    curl \
    tzdata

# Create dedicated non-root user
RUN adduser -D -u 1000 operon \
    && mkdir -p /home/operon/.operon \
    && chown -R operon:operon /home/operon

COPY --from=builder /usr/local/bin/operon /usr/local/bin/operon

USER operon
WORKDIR /home/operon

# Canonical Platform Environment Variables (Techstack Naming SSOT)
ENV DATA_DIR="/home/operon/.operon"
ENV GATEWAY_HOST="0.0.0.0"
ENV GATEWAY_PORT="8765"

EXPOSE 8765

HEALTHCHECK --interval=10s --timeout=3s --start-period=5s --retries=3 \
  CMD curl -f http://127.0.0.1:8765/api/v1/health || exit 1

ENTRYPOINT ["operon"]
CMD ["gateway", "start", "-H", "0.0.0.0", "-p", "8765"]
