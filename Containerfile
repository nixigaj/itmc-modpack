# syntax=docker/dockerfile:1
# glibc-based Ubuntu 24.04 (noble) + Eclipse Temurin 21 JRE so the JVM and
# Generational ZGC avoid musl allocator contention.

FROM eclipse-temurin:21-jre-noble AS builder

ARG VERSION=0.1.0
ENV VERSION=${VERSION}

RUN apt-get update && apt-get install -y --no-install-recommends python3 ca-certificates \
    && rm -rf /var/lib/apt/lists/*

WORKDIR /src
COPY VERSION pack.toml ./
COPY assets ./assets
COPY overrides ./overrides
COPY scripts/build.py ./scripts/build.py

RUN python3 scripts/build.py server --out /opt/itmc-server \
    && cd /opt/itmc-server \
    && INSTALLER="$(ls neoforge-*-installer.jar)" \
    && java -jar "$INSTALLER" --installServer \
    && rm -f "$INSTALLER" "$INSTALLER.log" startserver.bat startserver.sh run.bat run.sh \
    && rm -rf /src/.cache

FROM eclipse-temurin:21-jre-noble

ARG VERSION=0.1.0
LABEL org.opencontainers.image.title="ITMC ATM10 Server" \
      org.opencontainers.image.description="Custom All the Mods 10 NeoForge 1.21.1 server for itmc.se" \
      org.opencontainers.image.source="https://github.com/nixigaj/itmc-modpack" \
      org.opencontainers.image.version="${VERSION}"

RUN userdel -r ubuntu 2>/dev/null || true \
    && useradd -m -u 1000 -s /bin/bash minecraft \
    && mkdir -p /data /opt/itmc-server \
    && chown -R minecraft:minecraft /data /opt/itmc-server

COPY --from=builder --chown=minecraft:minecraft /opt/itmc-server /opt/itmc-server
COPY --chmod=0755 scripts/entrypoint.sh /usr/local/bin/entrypoint.sh

USER minecraft
WORKDIR /data

ENV EULA=FALSE \
    MEMORY_MIN=12G \
    MEMORY_MAX=16G \
    EXTRA_JVM_ARGS=""

EXPOSE 25565/tcp

ENTRYPOINT ["/usr/local/bin/entrypoint.sh"]
