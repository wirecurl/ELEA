# syntax=docker/dockerfile:1
# Tool versions follow mise.toml.

FROM --platform=$BUILDPLATFORM rust:1.100.0-slim-trixie AS web-module
RUN rustup target add wasm32-unknown-unknown
WORKDIR /src
COPY Cargo.toml Cargo.lock ./
COPY crates crates
COPY scripts/web-modules.sh scripts/
RUN --mount=type=cache,id=elea-cargo-registry,target=/usr/local/cargo/registry,sharing=locked \
    scripts/web-modules.sh /modules

FROM --platform=$BUILDPLATFORM node:26-trixie-slim AS web
WORKDIR /web
RUN npm install --global --no-fund --no-audit --ignore-scripts pnpm@12
COPY apps/web/package.json apps/web/pnpm-lock.yaml apps/web/.pnpmfile.cjs ./
RUN --mount=type=cache,id=elea-pnpm,target=/pnpm-store,sharing=locked \
    pnpm install --frozen-lockfile --store-dir /pnpm-store
# The API document, the looks and the examples its tests share with the server are beside it, as in the repository.
COPY crates/code-text/*.json /crates/code-text/
COPY crates/protocol/*.json /crates/protocol/
COPY crates/color/*.json /crates/color/
COPY crates/detail/*.json /crates/detail/
COPY crates/editing/*.json /crates/editing/
COPY apps/web/ ./
COPY --from=web-module /modules/ src/lib/
RUN pnpm build

# Rust cross-compiles on the build platform; emulating the target under QEMU is many times slower.
FROM --platform=$BUILDPLATFORM rust:1.100.0-slim-trixie AS server
ARG TARGETARCH
ENV CARGO_TARGET_AARCH64_UNKNOWN_LINUX_GNU_LINKER=aarch64-linux-gnu-gcc \
    CARGO_TARGET_X86_64_UNKNOWN_LINUX_GNU_LINKER=x86_64-linux-gnu-gcc
RUN set -eu; \
    case "$TARGETARCH" in \
      amd64) triple=x86_64-unknown-linux-gnu; gcc=gcc-x86-64-linux-gnu ;; \
      arm64) triple=aarch64-unknown-linux-gnu; gcc=gcc-aarch64-linux-gnu ;; \
      *) echo "unsupported architecture: $TARGETARCH" >&2; exit 1 ;; \
    esac; \
    if [ "$(dpkg --print-architecture)" != "$TARGETARCH" ]; then \
      apt-get update; \
      apt-get install -y --no-install-recommends "$gcc" "libc6-dev-$TARGETARCH-cross"; \
      rm -rf /var/lib/apt/lists/*; \
    fi; \
    rustup target add "$triple"; \
    echo "$triple" > /rust-target
WORKDIR /src
COPY Cargo.toml Cargo.lock ./
COPY crates crates
# The names on the map and the text on copies are drawn with the font of the desktop app.
COPY apps/linux/fonts apps/linux/fonts
RUN --mount=type=cache,id=elea-cargo-registry,target=/usr/local/cargo/registry,sharing=locked \
    --mount=type=cache,id=elea-target-$TARGETARCH,target=/src/target,sharing=locked \
    triple=$(cat /rust-target) \
    && cargo build --release --locked --package elea-server --package elea-media --package elea-ml --target "$triple" \
    && cd "target/$triple/release" \
    && cp elea-server elea-confine elea-ml /

FROM --platform=$BUILDPLATFORM debian:trixie-slim AS raw-decoder
ARG TARGETARCH
RUN set -eu; \
    case "$TARGETARCH" in \
      amd64) package=g++-x86-64-linux-gnu; compiler=x86_64-linux-gnu-g++ ;; \
      arm64) package=g++-aarch64-linux-gnu; compiler=aarch64-linux-gnu-g++ ;; \
      *) echo "unsupported architecture: $TARGETARCH" >&2; exit 1 ;; \
    esac; \
    dpkg --add-architecture "$TARGETARCH"; \
    apt-get update; \
    apt-get install -y --no-install-recommends binutils ca-certificates curl "$package" \
      "libjpeg62-turbo-dev:$TARGETARCH" "zlib1g-dev:$TARGETARCH"; \
    rm -rf /var/lib/apt/lists/*; \
    echo "$compiler" > /compiler
COPY crates/media/raw /crates/media/raw
COPY scripts/raw-decoder.sh /scripts/
RUN CXX=$(cat /compiler) /scripts/raw-decoder.sh /raw-decoder

# The script picks the release by the architecture it runs on, so this stage runs on the target.
FROM debian:trixie-slim AS onnxruntime
RUN apt-get update \
    && apt-get install -y --no-install-recommends ca-certificates curl \
    && rm -rf /var/lib/apt/lists/*
COPY scripts/onnxruntime.sh /onnxruntime.sh
RUN /onnxruntime.sh /onnxruntime && cd /onnxruntime && ln -s libonnxruntime.so.* libonnxruntime.so

FROM debian:trixie-slim
LABEL org.opencontainers.image.title="Elea" \
      org.opencontainers.image.description="A self-hosted photo library for a household" \
      org.opencontainers.image.source="https://github.com/wirecurl/ELEA" \
      org.opencontainers.image.licenses="AGPL-3.0-only"
# The server reads the zone TZ names from tzdata; without it every zone but UTC is unknown.
# ffmpeg brings the drivers of Mesa along, 190 MB that are only loaded to draw on a screen.
RUN apt-get update \
    && apt-get install -y --no-install-recommends ca-certificates ffmpeg libgomp1 libimage-exiftool-perl \
      libjpeg62-turbo libstdc++6 libvips-tools tzdata zlib1g \
    && rm -rf /var/lib/apt/lists/* \
    && rm /usr/lib/*-linux-gnu/libLLVM* /usr/lib/*-linux-gnu/libgallium-* /usr/lib/*-linux-gnu/libz3.so*
RUN groupadd --gid 10001 elea \
    && useradd --uid 10001 --gid 10001 --no-create-home --home-dir /nonexistent --shell /usr/sbin/nologin elea \
    && mkdir /data /derived \
    && chown 10001:10001 /data /derived
COPY --from=server /elea-server /elea-confine /elea-ml /usr/local/bin/
COPY --from=raw-decoder /raw-decoder/elea-raw /usr/local/bin/
COPY --from=raw-decoder /raw-decoder/COPYRIGHT /raw-decoder/LICENSE.* /usr/share/doc/elea/libraw/
COPY --from=onnxruntime /onnxruntime /usr/local/lib/onnxruntime
COPY --from=web /web/dist /app/web
COPY LICENSES /usr/share/doc/elea/LICENSES
COPY NOTICE /usr/share/doc/elea/
ENV ELEA_ADDR=0.0.0.0:8470 \
    ELEA_DATA_DIR=/data \
    ELEA_DERIVED_DIR=/derived \
    ELEA_WEB_DIR=/app/web \
    ORT_DYLIB_PATH=/usr/local/lib/onnxruntime/libonnxruntime.so
VOLUME ["/data", "/derived"]
EXPOSE 8470
USER 10001:10001
# bash's /dev/tcp stands in for curl, which the image does not need otherwise.
HEALTHCHECK --interval=30s --timeout=5s --start-period=10s \
    CMD ["bash", "-c", "exec 3<>/dev/tcp/127.0.0.1/${ELEA_ADDR##*:} && printf 'GET /api/health HTTP/1.1\\r\\nHost: localhost\\r\\nConnection: close\\r\\n\\r\\n' >&3 && head -n 1 <&3 | grep -q ' 200 '"]
ENTRYPOINT ["elea-server"]
