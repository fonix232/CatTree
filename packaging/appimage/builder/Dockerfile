FROM ubuntu:24.04@sha256:168a88cc61bdd95c8f871e3903d4e0a525e340c2b28a70dadd6d1503ecc7c391
ARG TARGETARCH
ENV CATTREE_APPIMAGE_TOOLS_DIR=/opt/cattree/appimage-tools

# The same native SDL dependencies as the prior Ubuntu AppImage job.
RUN apt-get -o Acquire::Retries=3 -o Acquire::http::Timeout=30 update \
    && apt-get -o Acquire::Retries=3 -o Acquire::http::Timeout=30 install -y --no-install-recommends \
      build-essential ca-certificates curl file python3 xz-utils pkg-config \
      cmake ninja-build squashfs-tools desktop-file-utils \
      libasound2-dev libdbus-1-dev libdecor-0-dev libdrm-dev libegl1-mesa-dev \
      libgbm-dev libgl1-mesa-dev libibus-1.0-dev libpipewire-0.3-dev libpulse-dev \
      libudev-dev libwayland-dev libx11-dev libxcursor-dev libxext-dev libxi-dev \
      libxinerama-dev libxkbcommon-dev libxrandr-dev libxss-dev libxtst-dev wayland-protocols \
    && rm -rf /var/lib/apt/lists/*

COPY builder/install-rust.sh /tmp/install-rust.sh
RUN test "$(dpkg --print-architecture)" = "$TARGETARCH" \
    && sh /tmp/install-rust.sh \
    && rm /tmp/install-rust.sh

COPY tools.sh /tmp/appimage-tools.sh
RUN sh /tmp/appimage-tools.sh fetch "$CATTREE_APPIMAGE_TOOLS_DIR" \
    && "$CATTREE_APPIMAGE_TOOLS_DIR/tool" --appimage-extract-and-run --version \
    && rm /tmp/appimage-tools.sh \
    && command -v file >/dev/null \
    && pkg-config --exists x11 wayland-client alsa
