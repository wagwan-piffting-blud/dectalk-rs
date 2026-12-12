# DECTalk for Linux: .deb and .AppImage, built in Ubuntu 22.04 so the result
# runs on glibc 2.35 and newer (Ubuntu 22.04+, Debian 12+, Raspberry Pi OS
# bookworm+). The context is the repo root; Dockerfile.dockerignore sends only
# dectalk-rs, gui and ttsbuild/ttsvoice/speechd.
#
# build_targets.ps1 runs it; by hand, from the repo root:
#     docker build --platform linux/amd64 -f gui/linux/Dockerfile \
#         --output type=local,dest=out .
#
# Built natively on each host (this machine or CI's ubuntu-24.04 for amd64,
# the Pi 5 or CI's ubuntu-24.04-arm for arm64): under qemu, compiling Tauri
# takes a long time.

# ttsbuild's docker/gui-base, published by its gui-base workflow: Ubuntu 22.04
# with Tauri's build dependencies, Rust stable, cargo-tauri and sccache. In CI,
# build_targets.ps1 hands this build the Actions cache's credentials as the
# secrets gha_token and gha_url, and rustc runs through sccache; without them
# it runs as is.
FROM ghcr.io/wagwan-piffting-blud/ttsbuild-gui-base:22.04 AS base

WORKDIR /src

FROM base AS build
# --build-arg TAURI_FLAGS=--verbose shows linuxdeploy's own output on failure
ARG TAURI_FLAGS=""
# The release version CI hands the build (ttsbuild/calver/SPEC.md); unset
# outside a release run.
ARG TTSBUILD_VERSION
ARG TTSBUILD_REPO
ARG TTSBUILD_TAURI_CONFIG
COPY dectalk-rs dectalk-rs
COPY gui gui
COPY ttsbuild/ttsvoice/speechd ttsbuild/ttsvoice/speechd
COPY ttsbuild/calver ttsbuild/calver
# Speak plays through WebKit's <audio>, which is GStreamer; the AppImage
# carries the plugins above (bundleMediaFramework in tauri.conf.json), or
# WebKit finds no autoaudiosink and its web process crashes. The gstreamer
# linuxdeploy plugin needs patchelf.
# linuxdeploy is itself an AppImage, and a container has no FUSE to mount it;
# its strip is too old for current toolchains' sections, hence NO_STRIP.
# The target cache has an id of its own: without one, BuildKit keys a cache
# mount by its path, and every engine's GUI build on one host would share
# /target, bundle folder and all.
ENV APPIMAGE_EXTRACT_AND_RUN=1 \
    NO_STRIP=true \
    CARGO_TARGET_DIR=/target
RUN --mount=type=cache,target=/root/.cargo/registry \
    --mount=type=cache,id=dectalk-gui-target,target=/target \
    --mount=type=secret,id=gha_token \
    --mount=type=secret,id=gha_url \
    if [ -s /run/secrets/gha_token ]; then \
        export ACTIONS_RUNTIME_TOKEN="$(cat /run/secrets/gha_token)" \
               ACTIONS_RESULTS_URL="$(cat /run/secrets/gha_url)" \
               ACTIONS_CACHE_SERVICE_V2=on SCCACHE_GHA_ENABLED=true; \
        if sccache --start-server; then \
            export RUSTC_WRAPPER=sccache; \
        else \
            echo "sccache did not start; compiling without it"; \
        fi; \
    fi \
    && if [ -n "$TTSBUILD_TAURI_CONFIG" ]; then \
        printf '%s' "$TTSBUILD_TAURI_CONFIG" > /tmp/ttsbuild-tauri.json && set -- --config /tmp/ttsbuild-tauri.json; \
    fi \
    && cd gui \
    && rm -rf /target/release/bundle \
    && cargo tauri build --bundles deb,appimage $TAURI_FLAGS "$@" \
    && n=$(/target/release/dectalk-gui --render 11025 < tools/check.txt | wc -c) \
    && echo "the renderer made $n bytes" && test "$n" -gt 10000 \
    && mkdir /out \
    && cp /target/release/bundle/deb/*.deb /target/release/bundle/appimage/*.AppImage /out/ \
    && { [ -z "$RUSTC_WRAPPER" ] || sccache --show-stats; }

FROM scratch
COPY --from=build /out/ /
