# The upstream Kanzo distribution is fetched unchanged and only at image build time.
FROM rust:1.100-bookworm AS download
ARG TARGETARCH
RUN set -eu; case "$TARGETARCH" in \
      arm64) cpu=aarch64; hash=32004867bd9ecd8662f4ef8167f7f965afa5cf685f89847945067188aeba06fb ;; \
      amd64) cpu=x86_64; hash=28dc8a84c1fb066a40bed09e4da4d6d857160b10f262786c121380756888299d ;; \
      *) exit 1 ;; esac; \
    curl -fsSL --retry 3 "https://github.com/emanuele-em/kanzo/releases/download/v0.4.3/kanzo-$cpu-unknown-linux-musl.tar.xz" -o /release.tar.xz; \
    echo "$hash  /release.tar.xz" | sha256sum -c -; \
    mkdir /dist /data; tar xf /release.tar.xz -C /dist --strip-components=1; \
    printf 'listen = "0.0.0.0"\nmcp_http = false\nhosts = ["kanzo"]\n' >/data/config.toml
FROM scratch
LABEL org.opencontainers.image.source="https://github.com/emanuele-em/kanzo" org.opencontainers.image.version="0.4.3" org.opencontainers.image.licenses="AGPL-3.0"
COPY --from=download /dist /dist
COPY --from=download --chown=65532:65532 /data /data
USER 65532:65532
ENV KANZO_HOME=/data HOME=/data
ENTRYPOINT ["/dist/kanzo","--no-open"]
