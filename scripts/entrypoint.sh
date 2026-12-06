#!/usr/bin/env bash
set -euo pipefail

PACK_DIR="/opt/itmc-server"
DATA_DIR="/data"

cd "$DATA_DIR"

if [[ "${EULA,,}" != "true" ]]; then
  echo "ERROR: You must accept the Minecraft EULA by setting EULA=TRUE." >&2
  exit 1
fi
printf 'eula=true\n' > "$DATA_DIR/eula.txt"

# Symlink immutable modpack assets so container updates cleanly refresh mods/loader
for item in libraries mods kubejs datapacks defaultconfigs server-icon.png; do
  if [[ -e "$PACK_DIR/$item" ]]; then
    if [[ -L "$DATA_DIR/$item" || ! -e "$DATA_DIR/$item" ]]; then
      ln -sfn "$PACK_DIR/$item" "$DATA_DIR/$item"
    fi
  fi
done

# Seed config/ on first boot without overwriting local edits or secrets (e.g. itmc.toml)
mkdir -p "$DATA_DIR/config"
cp -rn "$PACK_DIR/config/." "$DATA_DIR/config/" 2>/dev/null || true

# If itmc.toml is mounted outside /data (recommended: /config/itmc.toml:ro,Z), symlink it in
if [[ -f /config/itmc.toml && ! -e "$DATA_DIR/config/itmc.toml" ]]; then
  ln -sfn /config/itmc.toml "$DATA_DIR/config/itmc.toml"
fi

# Always keep BCC pack version in sync with the container image
if [[ -f "$PACK_DIR/config/bcc-common.toml" ]]; then
  cp -f "$PACK_DIR/config/bcc-common.toml" "$DATA_DIR/config/bcc-common.toml"
fi

# Seed server.properties on first boot
if [[ ! -f "$DATA_DIR/server.properties" && -f "$PACK_DIR/server.properties" ]]; then
  cp "$PACK_DIR/server.properties" "$DATA_DIR/server.properties"
fi

# Ensure local-only RCON is enabled with a persistent password for `podman exec -it itmc-atm10 rcon-cli`
if [[ -f "$DATA_DIR/server.properties" ]]; then
  RCON_PASS="${RCON_PASSWORD:-}"
  if [[ -z "$RCON_PASS" ]]; then
    RCON_PASS="$(grep -E '^rcon\.password=' "$DATA_DIR/server.properties" | tail -n 1 | cut -d= -f2- | tr -d '\r' || true)"
  fi
  if [[ -z "$RCON_PASS" && -f "$DATA_DIR/.rcon-password" ]]; then
    RCON_PASS="$(tr -d '[:space:]' < "$DATA_DIR/.rcon-password")"
  fi
  if [[ -z "$RCON_PASS" ]]; then
    RCON_PASS="$(od -An -tx1 -N16 /dev/urandom | tr -d ' \n')"
  fi
  umask 077
  printf '%s\n' "$RCON_PASS" > "$DATA_DIR/.rcon-password"
  umask 022

  set_prop() {
    local key="$1" val="$2" file="$DATA_DIR/server.properties"
    if grep -qE "^${key}=" "$file"; then
      sed -i -E "s|^${key}=.*|${key}=${val}|" "$file"
    else
      printf '%s=%s\n' "$key" "$val" >> "$file"
    fi
  }
  set_prop "enable-rcon" "true"
  set_prop "rcon.password" "$RCON_PASS"
  grep -qE '^rcon\.port=' "$DATA_DIR/server.properties" || printf 'rcon.port=25575\n' >> "$DATA_DIR/server.properties"
fi

# Allow overriding JVM args from /data/user_jvm_args.txt if present
JVM_ARGS_FILE="$PACK_DIR/user_jvm_args.txt"
if [[ -f "$DATA_DIR/user_jvm_args.txt" ]]; then
  JVM_ARGS_FILE="$DATA_DIR/user_jvm_args.txt"
fi

UNIX_ARGS="$(find "$PACK_DIR/libraries/net/neoforged/neoforge" -maxdepth 2 -name unix_args.txt | head -n 1)"
if [[ -z "$UNIX_ARGS" ]]; then
  echo "ERROR: NeoForge unix_args.txt not found under $PACK_DIR/libraries" >&2
  exit 1
fi

echo "==> Starting ITMC ATM10 ($(cat "$PACK_DIR/.itmc-pack-version" 2>/dev/null || echo unknown))"
echo "==> Heap: -Xms${MEMORY_MIN} -Xmx${MEMORY_MAX} | JVM args: ${JVM_ARGS_FILE}"

# shellcheck disable=SC2086
exec java \
  -Xms"${MEMORY_MIN}" \
  -Xmx"${MEMORY_MAX}" \
  @"${JVM_ARGS_FILE}" \
  ${EXTRA_JVM_ARGS} \
  @"${UNIX_ARGS}" \
  nogui
