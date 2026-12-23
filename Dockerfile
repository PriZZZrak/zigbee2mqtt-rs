# syntax=docker/dockerfile:1
ARG RUST_VERSION=1.100
# where the binary comes from: `build` compiles it here (for the platform being built),
# `prebuilt` takes the static binaries ci/build_all.sh cross-compiled, from the build context
# `bin` (`bin/<arch>/zigbee2mqtt-rs`, e.g. `bin/arm64/zigbee2mqtt-rs`)
ARG BINARY=build

# --- build: static binary --------------------------------------------------------------------
FROM rust:${RUST_VERSION}-alpine AS build
ARG RUST_VERSION
RUN apk add --no-cache musl-dev binutils
WORKDIR /src

# the musl target links statically by default (verified below); a smaller release binary
# without touching Cargo.toml: opt-level "s" is ~6.5 MB (a quarter) smaller than 3 and ~10%
# slower in script-heavy work (loading definitions), which the program never waits on
ENV CARGO_PROFILE_RELEASE_LTO=true \
    CARGO_PROFILE_RELEASE_CODEGEN_UNITS=1 \
    CARGO_PROFILE_RELEASE_OPT_LEVEL=s \
    CARGO_PROFILE_RELEASE_STRIP=true

# cargo registry and target/ live in BuildKit cache mounts that survive between builds: a
# Cargo.toml / Cargo.lock change rebuilds only the crates that changed instead of all of them.
# target/ is a cache mount, so the binary is copied out of it in the same step.
COPY Cargo.toml Cargo.lock ./
# the workspace crates; crates/devices/build.rs bundles the device definitions
# (crates/devices/definitions/<brand>/<device>.rhai), crates/protocol/build.rs generates the ZCL commands
COPY crates crates
COPY src src
# not position independent (as ci/cross-build.sh): a static PIE patches ~2.5 MB of static data at
# every start, which then stays private memory. `--target` keeps the flag off the build scripts
# and proc macros, which must stay position independent. Fail unless fully static (no shared
# library dependencies) and not a PIE.
RUN --mount=type=cache,target=/usr/local/cargo/registry,sharing=locked \
    --mount=type=cache,target=/usr/local/cargo/git,sharing=locked \
    --mount=type=cache,target=/src/target,id=z2m-rs-target-${RUST_VERSION},sharing=locked \
    target="$(rustc -vV | sed -n 's/^host: //p')" \
    && RUSTFLAGS="-C relocation-model=static" \
       cargo build --release --locked --target "${target}" --bin zigbee2mqtt-rs \
    && ! readelf -d "target/${target}/release/zigbee2mqtt-rs" | grep -q '(NEEDED)' \
    && readelf -h "target/${target}/release/zigbee2mqtt-rs" | grep -q 'EXEC' \
    && cp "target/${target}/release/zigbee2mqtt-rs" /zigbee2mqtt-rs

# --- prebuilt: a binary compiled outside (only built with BINARY=prebuilt) ------------------
FROM scratch AS prebuilt
ARG TARGETARCH
# linux/arm/v7 and linux/arm/v6 are `armv7` and `armv6`; the others have no variant
ARG TARGETVARIANT
COPY --from=bin ${TARGETARCH}${TARGETVARIANT}/zigbee2mqtt-rs /zigbee2mqtt-rs

FROM ${BINARY} AS binary

# --- web UI + settings schema (GPL-3.0 zigbee2mqtt artifacts, fetched at build time) ---------
# the same for every architecture: runs on the build platform (no emulation)
FROM --platform=$BUILDPLATFORM alpine:3 AS assets
RUN apk add --no-cache bash curl tar tzdata
WORKDIR /src
COPY scripts scripts
ARG Z2M_VERSION=2.14.4
ARG WINDFRONT_VERSION=2.15.5
RUN Z2M_VERSION=${Z2M_VERSION} WINDFRONT_VERSION=${WINDFRONT_VERSION} ./scripts/fetch-assets.sh

# --- runtime ---------------------------------------------------------------------------------
FROM scratch
# time zones for TZ=... (Tuya time sync, last_seen: ISO_8601_local)
COPY --from=assets /usr/share/zoneinfo /usr/share/zoneinfo
WORKDIR /app
COPY --from=binary /zigbee2mqtt-rs /app/zigbee2mqtt-rs
COPY --from=assets /src/assets /app/assets

# configuration.yaml, database.db, state.json, coordinator_backup.json; own definitions in
# /app/data/external_converters (optional, ignored when missing)
VOLUME /app/data
EXPOSE 8080
ENV TZ=UTC
# `docker exec <container> /app/zigbee2mqtt-rs validate` checks own definitions (the working
# directory's data/external_converters) without starting a second server
ENTRYPOINT ["/app/zigbee2mqtt-rs"]

CMD ["--data", "/app/data"]
