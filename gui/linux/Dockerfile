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

FROM ubuntu:22.04 AS base

ENV DEBIAN_FRONTEND=noninteractive
RUN apt-get update && apt-get install -y --no-install-recommends \
        build-essential ca-certificates curl wget file pkg-config \
        libwebkit2gtk-4.1-dev libxdo-dev libssl-dev libayatana-appindicator3-dev librsvg2-dev \
        xdg-utils \
        gstreamer1.0-plugins-base gstreamer1.0-plugins-good patchelf \
    && rm -rf /var/lib/apt/lists/*

RUN curl -sSf https://sh.rustup.rs | sh -s -- -y --profile minimal --default-toolchain stable
ENV PATH=/root/.cargo/bin:$PATH
# Tauri's own build, not `cargo install`: compiling it took CI ~10 minutes a
# run. It needs glibc 2.35 at most. Keep in step with TAURI_CLI_VERSION in
# ttsbuild's engine.yml.
ARG TAURI_CLI_VERSION=2.13.0
RUN curl -fsSL "https://github.com/tauri-apps/tauri/releases/download/tauri-cli-v${TAURI_CLI_VERSION}/cargo-tauri-$(uname -m)-unknown-linux-gnu.tgz" \
        | tar -xz -C /root/.cargo/bin cargo-tauri \
    && cargo tauri --version

WORKDIR /src

FROM base AS build
# --build-arg TAURI_FLAGS=--verbose shows linuxdeploy's own output on failure
ARG TAURI_FLAGS=""
COPY dectalk-rs dectalk-rs
COPY gui gui
COPY ttsbuild/ttsvoice/speechd ttsbuild/ttsvoice/speechd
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
    cd gui \
    && rm -rf /target/release/bundle \
    && cargo tauri build --bundles deb,appimage $TAURI_FLAGS \
    && n=$(/target/release/dectalk-gui --render 11025 < tools/check.txt | wc -c) \
    && echo "the renderer made $n bytes" && test "$n" -gt 10000 \
    && mkdir /out \
    && cp /target/release/bundle/deb/*.deb /target/release/bundle/appimage/*.AppImage /out/

FROM scratch
COPY --from=build /out/ /
