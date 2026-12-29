FROM rust:1.100-bookworm AS build
WORKDIR /app
RUN apt-get update -qq && apt-get install -y --no-install-recommends musl-tools && rm -rf /var/lib/apt/lists/*
ENV TARGET_CC=musl-gcc
RUN rustup target add "$(uname -m)-unknown-linux-musl"
COPY . .
RUN --mount=type=cache,id=zakupki-crates,target=/usr/local/cargo/registry,sharing=locked \
    --mount=type=cache,id=zakupki-target,target=/app/target,sharing=locked \
    set -eu; target="$(uname -m)-unknown-linux-musl"; \
    cargo build --release --workspace --locked --target "$target"; \
    cp "target/$target/release/zakupki-agents" /agents; \
    cp "target/$target/release/zakupki-registry" /registry; \
    cp "target/$target/release/zakupki-store" /store; mkdir /empty; touch /empty/.keep; \
    cp "target/$target/release/zakupki-mcp" /mcp

FROM scratch AS registry
COPY --from=build /registry /registry
USER 65532:65532
ENTRYPOINT ["/registry"]

FROM scratch AS mcp
COPY --from=build /mcp /mcp
USER 65532:65532
ENTRYPOINT ["/mcp"]

FROM scratch AS store
COPY --from=build /store /store
COPY --from=build --chown=65532:65532 /empty /data
USER 65532:65532
ENTRYPOINT ["/store"]

FROM scratch AS agents
COPY --from=build /agents /agents
USER 65532:65532
ENTRYPOINT ["/agents"]
