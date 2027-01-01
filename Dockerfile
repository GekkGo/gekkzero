# Build with the signed Rust release tree as the context.
FROM rust:1.101.0-bookworm@sha256:2c873f08f668851095c2df73442a1a3097ba696d5a3ad46b05b52b69cf6b2e19 AS build
WORKDIR /src
COPY Cargo.toml Cargo.lock ./
COPY crates/ crates/
RUN cargo build --locked --release -p gekkzero-cli --bin gekkzero

FROM gcr.io/distroless/cc-debian13:nonroot@sha256:147226966a55b5d45e282d5c504872f2b0abcc2ef2a3a7eba44f8e175f872bdd
ARG VERSION
ARG REVISION
LABEL org.opencontainers.image.title="GekkZero CLI" \
      org.opencontainers.image.description="Run simulated benchmarks and record, inspect or replay sensor traces." \
      org.opencontainers.image.source="https://github.com/GekkGo/gekkzero" \
      org.opencontainers.image.url="https://zero.gekkgo.com" \
      org.opencontainers.image.licenses="Apache-2.0 OR MIT" \
      org.opencontainers.image.version="$VERSION" \
      org.opencontainers.image.revision="$REVISION"
COPY --from=build /src/target/release/gekkzero /usr/local/bin/gekkzero
COPY LICENSE LICENSE-APACHE LICENSE-MIT NOTICE /usr/share/licenses/gekkzero/
WORKDIR /data
USER 65532:65532
ENTRYPOINT ["/usr/local/bin/gekkzero"]
CMD ["--help"]
