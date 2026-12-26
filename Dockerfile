# Build lorx serve. The workspace uses edition 2024, so the builder tracks current stable Rust.
FROM rust:1-bookworm AS build
WORKDIR /src
COPY . .
RUN cargo build --release --locked -p lorx-server --bin lorx

# Runtime: git 2.45+ for `git init --ref-format=files`. Debian 13 (trixie) ships a new enough git.
# Production builds git from source at deploy/gcp/GIT_VERSION; this image uses the distro package.
FROM debian:trixie-slim
RUN apt-get update \
    && apt-get install -y --no-install-recommends ca-certificates git \
    && git init --quiet --bare --ref-format=files /tmp/lorx-git-check \
    && rm -rf /tmp/lorx-git-check /var/lib/apt/lists/* \
    && useradd --system --home /var/lib/lorx --create-home --shell /usr/sbin/nologin lorx

COPY --from=build /src/target/release/lorx /usr/local/bin/lorx

USER lorx
WORKDIR /var/lib/lorx
ENV LORX_LISTEN=0.0.0.0:4040 \
    LORX_DATA_DIR=/var/lib/lorx \
    LORX_LOG__FORMAT=json
EXPOSE 4040
VOLUME ["/var/lib/lorx"]
# lorx serve reads LORX_* after the optional --config file. Flags still win.
ENTRYPOINT ["lorx", "serve"]
