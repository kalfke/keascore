# syntax=docker/dockerfile:1

FROM docker.io/library/rust:1-slim-trixie AS build
WORKDIR /src
# Build dependencies first so they're cached between source changes.
COPY Cargo.toml Cargo.lock ./
RUN mkdir src && echo 'fn main() {}' > src/main.rs \
 && cargo build --release --locked \
 && rm -rf src target/release/.fingerprint/keascore-*
COPY migrations ./migrations
COPY static ./static
COPY follows.default.json ./
COPY src ./src
RUN touch src/main.rs && cargo build --release --locked

FROM docker.io/library/debian:trixie-slim
RUN apt-get update \
 && apt-get install -y --no-install-recommends ca-certificates \
 && rm -rf /var/lib/apt/lists/* \
 && useradd --uid 1000 --create-home keascore \
 && mkdir /data && chown keascore:keascore /data
COPY --from=build /src/target/release/keascore /usr/local/bin/keascore
USER keascore
ENV KEASCORE_DATA_DIR=/data \
    KEASCORE_BIND=0.0.0.0:8080
VOLUME /data
EXPOSE 8080
ENTRYPOINT ["/usr/local/bin/keascore"]
