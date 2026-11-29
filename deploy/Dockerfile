# syntax=docker/dockerfile:1
# check=skip=FromPlatformFlagConstDisallowed
# Obraz serwera dla linux/amd64. Budowanie z głównego folderu repozytorium:
#   docker build --platform linux/amd64 -f deploy/Dockerfile -t titanium-server .

# Kompilator działa na procesorze komputera, który buduje obraz (szybciej niż
# w emulatorze), a program powstaje dla podstawowego x86-64. Nie ustawiamy
# `target-cpu`: serwer musi działać też na starych procesorach.
FROM --platform=$BUILDPLATFORM rust:1.100-slim-trixie@sha256:24516ae4487ab804e3db145c93f7240e58e225587ab9b7c62ea31a218727bf67 AS build
RUN set -eu; \
    packages=gcc-x86-64-linux-gnu; \
    if [ "$(dpkg --print-architecture)" != amd64 ]; then packages="$packages libc6-dev-amd64-cross"; fi; \
    apt-get update; \
    apt-get install -y --no-install-recommends $packages; \
    rustup target add x86_64-unknown-linux-gnu
ENV CC_x86_64_unknown_linux_gnu=x86_64-linux-gnu-gcc \
    CARGO_TARGET_X86_64_UNKNOWN_LINUX_GNU_LINKER=x86_64-linux-gnu-gcc
WORKDIR /src
COPY . .
RUN --mount=type=cache,target=/usr/local/cargo/registry \
    --mount=type=cache,target=/src/target \
    cargo build --locked --profile server --target x86_64-unknown-linux-gnu -p titanium-server \
    && cp target/x86_64-unknown-linux-gnu/server/titanium-server /titanium-server

# Tylko biblioteka C i pliki systemowe: bez powłoki i menedżera pakietów.
FROM --platform=linux/amd64 gcr.io/distroless/cc-debian13@sha256:e8343d4a7da8bb210df0c3ea29de38bbadbba6c773bed0cd8bde506fca3a5c44
LABEL org.opencontainers.image.source="https://github.com/zer02dev/TitaniumWorkshop" \
      org.opencontainers.image.description="TitaniumWorkshop sync server" \
      org.opencontainers.image.licenses="AGPL-3.0-or-later"
COPY --from=build /titanium-server /usr/local/bin/titanium-server
COPY LICENSE /LICENSE
ENV TITANIUM_STATE=/state TITANIUM_DATA=/data
USER 10001:10001
EXPOSE 8443
STOPSIGNAL SIGTERM
HEALTHCHECK --interval=60s --timeout=15s --start-period=60s --start-interval=2s --retries=3 \
    CMD ["titanium-server", "health"]
ENTRYPOINT ["titanium-server"]
CMD ["serve"]
