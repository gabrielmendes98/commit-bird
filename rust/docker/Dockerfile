# syntax=docker/dockerfile:1
#
# commit-bird-mock: local mock of the OpenAI and Groq APIs for Commit Bird.
# Build context is the rust/ directory (compose.yml sets it); Dockerfile.dockerignore limits the
# context to Cargo.lock, crates/mock and docker/workspace.toml.
#
#   docker compose -f rust/docker/compose.yml up -d --build

FROM rust:1.99-slim-bookworm AS build
WORKDIR /src
# A one-member workspace instead of the real one, whose other crates need Windows-only dependencies.
COPY docker/workspace.toml Cargo.toml
COPY Cargo.lock Cargo.lock
COPY crates/mock crates/mock
RUN --mount=type=cache,target=/usr/local/cargo/registry \
    --mount=type=cache,target=/src/target \
    cargo build --release -p commit-bird-mock --bin commit-bird-mock \
 && install -D target/release/commit-bird-mock /out/commit-bird-mock

FROM debian:bookworm-slim
COPY --from=build /out/commit-bird-mock /usr/local/bin/commit-bird-mock
ENV PORT=8787 \
    MOCK_DELAY_MS=25
EXPOSE 8787
USER 65534:65534
# bookworm-slim has no curl; the binary probes GET /health itself.
HEALTHCHECK --interval=10s --timeout=3s --start-period=3s --retries=3 \
    CMD ["commit-bird-mock", "--healthcheck"]
CMD ["commit-bird-mock"]
