# syntax=docker/dockerfile:1
# glibc-based Ubuntu 24.04 (noble) + Eclipse Temurin 21 JRE so the JVM and
# Generational ZGC avoid musl allocator contention.

FROM eclipse-temurin:21-jre-noble AS builder

ARG VERSION=0.2.1
ENV VERSION=${VERSION}

RUN apt-get update && apt-get install -y --no-install-recommends python3 ca-certificates \
    && rm -rf /var/lib/apt/lists/*

WORKDIR /src
COPY VERSION pack.toml ./
COPY assets ./assets
COPY overrides ./overrides
COPY scripts/build.py ./scripts/build.py

ARG RCON_CLI_VERSION=1.10.0
RUN mkdir -p /usr/local/libexec \
    && python3 -c "import tarfile, urllib.request, io; \
    url='https://github.com/itzg/rcon-cli/releases/download/${RCON_CLI_VERSION}/rcon-cli_${RCON_CLI_VERSION}_linux_amd64.tar.gz'; \
    data=urllib.request.urlopen(url, timeout=60).read(); \
    tf=tarfile.open(fileobj=io.BytesIO(data), mode='r:gz'); \
    m=tf.getmember('rcon-cli'); \
    open('/usr/local/libexec/rcon-cli', 'wb').write(tf.extractfile(m).read())" \
    && chmod 0755 /usr/local/libexec/rcon-cli

RUN python3 scripts/build.py server --out /opt/itmc-server \
    && cd /opt/itmc-server \
    && INSTALLER="$(ls neoforge-*-installer.jar)" \
    && java -jar "$INSTALLER" --installServer \
    && rm -f "$INSTALLER" "$INSTALLER.log" startserver.bat startserver.sh run.bat run.sh \
    && rm -rf /src/.cache

FROM eclipse-temurin:21-jre-noble

ARG VERSION=0.2.1
LABEL org.opencontainers.image.title="ITMC ATM10 Server" \
      org.opencontainers.image.description="Custom All the Mods 10 NeoForge 1.21.1 server for itmc.se" \
      org.opencontainers.image.source="https://github.com/nixigaj/itmc-modpack" \
      org.opencontainers.image.version="${VERSION}"

RUN userdel -r ubuntu 2>/dev/null || true \
    && useradd -m -u 1000 -s /bin/bash minecraft \
    && mkdir -p /data /opt/itmc-server /usr/local/libexec \
    && chown -R minecraft:minecraft /data /opt/itmc-server

COPY --from=builder --chown=minecraft:minecraft /opt/itmc-server /opt/itmc-server
COPY --from=builder --chmod=0755 /usr/local/libexec/rcon-cli /usr/local/libexec/rcon-cli
COPY --chmod=0755 scripts/rcon-cli /usr/local/bin/rcon-cli
COPY --chmod=0755 scripts/entrypoint.sh /usr/local/bin/entrypoint.sh

USER minecraft
WORKDIR /data

ENV EULA=FALSE \
    MEMORY_MIN=12G \
    MEMORY_MAX=16G \
    EXTRA_JVM_ARGS=""

EXPOSE 25565/tcp

ENTRYPOINT ["/usr/local/bin/entrypoint.sh"]
