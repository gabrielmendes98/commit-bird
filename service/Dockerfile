FROM rust:1.99.1-bookworm AS build
WORKDIR /source
COPY Cargo.toml Cargo.lock build.rs ./
COPY src src
COPY web web
COPY migrations migrations
RUN cargo build --release --locked

FROM debian:bookworm-slim
RUN apt-get update && apt-get install -y --no-install-recommends ca-certificates && rm -rf /var/lib/apt/lists/*
COPY --from=build /source/target/release/commit-bird-api /usr/local/bin/commit-bird-api
USER 65532:65532
CMD ["/usr/local/bin/commit-bird-api", "--serve-only"]
