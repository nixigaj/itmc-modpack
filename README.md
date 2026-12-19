# ITMC ATM10 Modpack

Custom **All the Mods 10 (8.8)** modpack (`Minecraft 1.21.1`, `NeoForge 21.1.268`) for `itmc.se`, built declaratively from [`pack.toml`](pack.toml) with no mod JARs committed to Git.

## What's Added on Top of ATM10 8.8

| Mod | Side | Purpose |
|---|---|---|
| **Distant Horizons** (`3.4.0`) | Client + Server | Distant LOD rendering (compatible with ATM10's Sodium + Iris) |
| **Better Days** (`3.3.6.3`) | Client + Server | Smooth 1-player sleep night acceleration + configurable day/night cycle speed (`config/betterdays-common.toml`) |
| **EntityCulling** (`1.12.2`) | Client | Skips rendering occluded block/tile entities in large tech bases |
| **Building Gadgets Extra** (`0.0.9`) + **PacketWeave** / **OpenUI MC** | Client + Server | Adds template mirroring (flipping) and Builder's Multitool for Building Gadgets 2 |
| **Framed Blocks Building Gadgets Support** (`0.1.0`) | Client + Server | Preserves FramedBlocks camo & material data when copying/pasting with Building Gadgets 2 |
| **Building Gadgets2 AE2 Addon** (`1.3.0`) | Client + Server | Adds AE2 auto-crafting to standard Building Gadgets 2 build, exchange, and copy-paste queues |
| **ITMC Whitelist** (`0.4.5`) | Server | Real-time WebSocket whitelist synced with [`itmc-infra`](https://github.com/nixigaj/itmc-infra) (`itmc.se`) |
| **Chunky** (`1.4.23`) | Server | World chunk pre-generation (`/chunky radius ...`, `/chunky start`) |
| **TAB** (`5.5.0`) | Server | Custom tab list header/footer showing server title, online count, ping, TPS, MSPT, and RAM usage |
| **ServerCore** (`1.5.19`) | Server | Dynamic view/simulation distance & activation-range optimization (pairs well with Distant Horizons) |
| **Lithium** (`0.15.4`) | Server | General server-side tick, AI, and physics optimizations |
| **Krypton FNP** (`0.2.28.1`) | Server | Netty packet compression/encoding optimization |
| **Noisium** (`2.3.0`) | Server | Faster worldgen noise calculation |

*(Already included in ATM10 8.6: **Railcraft Reborn** High-Speed Tracks + **Create** Trains, **Corail Tombstone** + **JourneyMap** death waypoints, **FTB Chunks** + **Flux Networks** + **Mekanism** chunk loaders, **ModernFix**, **FerriteCore**, **All The Leaks**, **Spark**, **Observable**.)*

---

## Installing the Client (PrismLauncher)

1. Download the latest `itmc-atm10-<version>-prism.zip` from the [GitHub Releases](https://github.com/nixigaj/itmc-modpack/releases) page.
2. Open **PrismLauncher** → click **Add Instance** → select **Import** on the left sidebar.
3. Choose the downloaded `.zip` (or paste its GitHub Release download URL directly) and click **OK**.
4. Everything is pre-configured automatically (no external mod warnings):
   - **NeoForge `21.1.268`** + all ATM10 8.8 & ITMC mods included
   - Custom **ITMC** pack icon and `itmc.se` pre-populated in the multiplayer server list
   - **Generational ZGC** JVM flags pre-filled (`OverrideMemory=false`, so PrismLauncher's global RAM settings still apply)
   - **Distant Horizons** rendering disabled by default (enable anytime in-game via the Distant Horizons settings button)
5. Make sure PrismLauncher is set to use **Java 21** with **8–12 GB RAM** allocated (Settings → Java).

---

## Deploying the Server (Rootless Podman Quadlet)

The server container (`ghcr.io/nixigaj/itmc-modpack:latest`) is built on **Ubuntu 24.04 (glibc)** with **Eclipse Temurin 21 JRE** and tuned with **Generational ZGC** (`-XX:+UseZGC -XX:+ZGenerational`) in [`overrides/server/user_jvm_args.txt`](overrides/server/user_jvm_args.txt).

1. Create persistent data and config directories on the server:

```bash
mkdir -p ~/.config/itmc-atm10 ~/.local/share/itmc-atm10/data/config
cp overrides/server/config/itmc.toml.example ~/.config/itmc-atm10/itmc.toml
```

2. Edit `~/.config/itmc-atm10/itmc.toml` and paste the `api_token` generated in the admin panel at `https://itmc.se/admin`.

3. Copy the Quadlet unit file to `~/.config/containers/systemd/itmc-atm10.container`:

```bash
mkdir -p ~/.config/containers/systemd
cp deploy/itmc-atm10.container ~/.config/containers/systemd/itmc-atm10.container
```

Edit `MEMORY_MIN` / `MEMORY_MAX` in `~/.config/containers/systemd/itmc-atm10.container` to match your host RAM (defaults to `16G` / `20G`).

4. Enable and start the server:

```bash
systemctl --user daemon-reload
systemctl --user enable --now itmc-atm10.service
# Keep running after SSH logout:
loginctl enable-linger "$USER"
```

5. Useful server commands:

```bash
# Follow live logs
journalctl --user -u itmc-atm10.service -f

# Interactive server console via RCON (Ctrl+D to exit, Zellij-safe)
podman exec -it itmc-atm10 rcon-cli
# Or run a single command:
podman exec itmc-atm10 rcon-cli "chunky status"

# Update container image when a new version is tagged
podman auto-update
# or manually:
podman pull ghcr.io/nixigaj/itmc-modpack:latest && systemctl --user restart itmc-atm10.service
```

### Tuning Day/Night Cycle Speed & Pre-generating Chunks

- **Day/night cycle speed**: Edit `~/.local/share/itmc-atm10/data/config/betterdays-common.toml` (`daySpeed = 0.5` and `nightSpeed = 0.5` for 2x longer days/nights) and restart.
- **Chunk pre-generation** (recommended before opening to players):
  ```text
  chunky world minecraft:overworld
  chunky radius 4000
  chunky start
  ```

---

## Building & Releasing Locally

```bash
# Build the PrismLauncher client .zip into dist/
make client

# Build and import into the local portable PrismLauncher (.toolchains/prismlauncher)
make prism-import

# Build the bare-metal server directory into build/server/
make server

# Build the container image locally with Podman
make container-build

# Bump version, tag, push (triggers GHCR server image build), and publish client .zip to GitHub Releases
make release V=0.1.0
```
