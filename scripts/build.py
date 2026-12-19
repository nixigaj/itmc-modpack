#!/usr/bin/env python3
"""Build ITMC ATM10 client (PrismLauncher / CurseForge .zip) and server directory.

Zero external dependencies — uses Python 3.11+ standard library only.
"""

from __future__ import annotations

import argparse
import base64
import hashlib
import json
import os
import shutil
import struct
import sys
import tomllib
import urllib.request
import zipfile
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
CACHE_DIR = ROOT / ".cache"
DIST_DIR = ROOT / "dist"
BUILD_DIR = ROOT / "build"
USER_AGENT = "itmc-modpack-builder/1.0 (+https://github.com/nixigaj/itmc-modpack)"


def read_version() -> str:
    return (ROOT / "VERSION").read_text(encoding="utf-8").strip()


def load_pack() -> dict:
    with (ROOT / "pack.toml").open("rb") as f:
        return tomllib.load(f)


def file_hash(path: Path, algo: str) -> str:
    h = hashlib.new(algo)
    with path.open("rb") as f:
        for chunk in iter(lambda: f.read(1 << 20), b""):
            h.update(chunk)
    return h.hexdigest()


def download(url: str, dest: Path, sha256: str | None = None, sha512: str | None = None) -> Path:
    dest.parent.mkdir(parents=True, exist_ok=True)

    def verify(p: Path) -> bool:
        if not p.exists() or p.stat().st_size == 0:
            return False
        if sha512 and file_hash(p, "sha512") != sha512:
            return False
        if sha256 and file_hash(p, "sha256") != sha256:
            return False
        return True

    if verify(dest):
        print(f"  [cache] {dest.name}")
        return dest

    print(f"  [fetch] {dest.name} <- {url}")
    tmp = dest.with_suffix(dest.suffix + ".part")
    req = urllib.request.Request(url, headers={"User-Agent": USER_AGENT})
    with urllib.request.urlopen(req, timeout=120) as resp, tmp.open("wb") as out:
        total = int(resp.headers.get("Content-Length") or 0)
        done = 0
        while True:
            chunk = resp.read(1 << 20)
            if not chunk:
                break
            out.write(chunk)
            done += len(chunk)
            if total > 20 * 1024 * 1024 and done % (50 * 1024 * 1024) < (1 << 20):
                pct = done * 100 // total
                print(f"          {done // (1 << 20)} / {total // (1 << 20)} MB ({pct}%)", flush=True)

    if sha512:
        got = file_hash(tmp, "sha512")
        if got != sha512:
            tmp.unlink(missing_ok=True)
            raise RuntimeError(f"SHA-512 mismatch for {dest.name}: expected {sha512}, got {got}")
    if sha256:
        got = file_hash(tmp, "sha256")
        if got != sha256:
            tmp.unlink(missing_ok=True)
            raise RuntimeError(f"SHA-256 mismatch for {dest.name}: expected {sha256}, got {got}")

    tmp.replace(dest)
    return dest


def build_servers_dat(name: str, ip: str, icon_path: Path | None) -> bytes:
    """Build an uncompressed Minecraft servers.dat NBT binary."""

    def nbt_string(val: str) -> bytes:
        b = val.encode("utf-8")
        return struct.pack(">H", len(b)) + b

    def tag_string(key: str, val: str) -> bytes:
        return b"\x08" + nbt_string(key) + nbt_string(val)

    def tag_byte(key: str, val: int) -> bytes:
        return b"\x01" + nbt_string(key) + struct.pack(">b", val)

    entry = bytearray()
    entry += tag_string("name", name)
    entry += tag_string("ip", ip)
    entry += tag_byte("acceptTextures", 1)
    if icon_path and icon_path.exists():
        icon_b64 = base64.b64encode(icon_path.read_bytes()).decode("ascii")
        entry += tag_string("icon", icon_b64)
    entry += b"\x00"  # end of server compound

    root = bytearray()
    root += b"\x0a" + nbt_string("")  # root TAG_Compound
    root += b"\x09" + nbt_string("servers") + b"\x0a" + struct.pack(">i", 1)  # TAG_List of 1 compound
    root += entry
    root += b"\x00"  # end of root compound
    return bytes(root)


def render_override_bytes(rel: str, data: bytes, version: str, pack_name: str) -> bytes:
    if rel == "config/bcc-common.toml":
        text = data.decode("utf-8")
        lines = []
        for line in text.splitlines():
            if line.strip().startswith("modpackVersion"):
                lines.append(f'\tmodpackVersion = "{version}"')
            elif line.strip().startswith("modpackName"):
                lines.append(f'\tmodpackName = "{pack_name}"')
            else:
                lines.append(line)
        return ("\n".join(lines) + "\n").encode("utf-8")
    return data


def collect_overrides(dirs: list[Path], version: str, pack_name: str) -> dict[str, bytes]:
    files: dict[str, bytes] = {}
    for d in dirs:
        if not d.exists():
            continue
        for p in sorted(d.rglob("*")):
            if p.is_file():
                rel = p.relative_to(d).as_posix()
                files[rel] = render_override_bytes(rel, p.read_bytes(), version, pack_name)
    return files


def fetch_mods(pack: dict, sides: set[str]) -> list[tuple[dict, Path]]:
    result = []
    for mod in pack.get("mods", []):
        if mod["side"] not in sides:
            continue
        dest = CACHE_DIR / "mods" / mod["filename"]
        download(mod["url"], dest, sha256=mod.get("sha256"), sha512=mod.get("sha512"))
        result.append((mod, dest))
    return result


def find_prism_base_instance(explicit: Path | None) -> Path:
    if explicit:
        if not (explicit / "minecraft" / "mods").is_dir():
            raise RuntimeError(f"PrismLauncher base instance missing minecraft/mods: {explicit}")
        return explicit
    instances_dir = ROOT / ".toolchains" / "prismlauncher" / "instances"
    if instances_dir.is_dir():
        candidates = sorted(
            [
                p
                for p in instances_dir.iterdir()
                if p.is_dir() and not p.name.startswith(".") and (p / "minecraft" / "mods").is_dir()
            ],
            key=lambda p: p.stat().st_mtime,
            reverse=True,
        )
        if candidates:
            return candidates[0]
    raise RuntimeError(
        "No local PrismLauncher instance found under .toolchains/prismlauncher/instances/. "
        "Run 'make prism-bootstrap' first to let PrismLauncher download ATM10's base CurseForge mods."
    )


def build_mmc_pack_json(mc_version: str, neoforge_version: str) -> bytes:
    data = {
        "components": [
            {
                "cachedConflicts": [{"uid": "org.lwjgl"}],
                "cachedName": "LWJGL 3",
                "cachedVersion": "3.3.3",
                "cachedVolatile": True,
                "dependencyOnly": True,
                "uid": "org.lwjgl3",
                "version": "3.3.3",
            },
            {
                "cachedName": "Minecraft",
                "cachedRequires": [{"suggests": "3.3.3", "uid": "org.lwjgl3"}],
                "cachedVersion": mc_version,
                "important": True,
                "uid": "net.minecraft",
                "version": mc_version,
            },
            {
                "cachedConflicts": [
                    {"uid": "com.mumfrey.liteloader"},
                    {"uid": "net.fabricmc.fabric-loader"},
                    {"uid": "net.minecraftforge"},
                    {"uid": "org.quiltmc.quilt-loader"},
                ],
                "cachedName": "NeoForge",
                "cachedRequires": [{"equals": mc_version, "uid": "net.minecraft"}],
                "cachedVersion": neoforge_version,
                "uid": "net.neoforged",
                "version": neoforge_version,
            },
        ],
        "formatVersion": 1,
    }
    return (json.dumps(data, indent=4) + "\n").encode("utf-8")


def build_prism_client(pack: dict, version: str, base_instance: Path | None = None) -> Path:
    """Build a native PrismLauncher instance .zip (zero trust warnings, pre-filled JVM args)."""
    print(f"==> Building native PrismLauncher .zip for {pack['pack']['name']} v{version}")
    base = pack["base"]
    base_zip = download(
        base["client_url"],
        CACHE_DIR / base["client_filename"],
        sha256=base.get("client_sha256"),
    )
    prism_base = find_prism_base_instance(base_instance)
    print(f"  [base-instance] {prism_base}")

    extra_client_mods = fetch_mods(pack, {"both", "client"})
    extra_mod_filenames = {m["filename"] for m, _ in extra_client_mods}
    extra_mod_prefixes = tuple(
        p.lower()
        for p in (
            "DistantHorizons-",
            "betterdays-",
            "entityculling-",
            "building-gadgets-extra-",
            "packetweave-",
            "openui-mc-",
            "framedbg2support-",
            "me_building_gadgets-",
            "bgt_ae2_addon-",
        )
    )

    overrides = collect_overrides(
        [ROOT / "overrides" / "common", ROOT / "overrides" / "client"],
        version,
        pack["pack"]["name"],
    )
    icon_path = ROOT / "assets" / "icon.png"
    overrides["servers.dat"] = build_servers_dat(
        pack["pack"]["server_name"],
        pack["pack"]["server_address"],
        icon_path if icon_path.exists() else None,
    )

    slug = pack["pack"]["slug"]
    jvm_args = pack["pack"].get("client_jvm_args", "")
    instance_cfg = (
        "[General]\n"
        "ConfigVersion=1.3\n"
        "InstanceType=OneSix\n"
        f"JvmArgs={jvm_args}\n"
        f"OverrideJavaArgs={'true' if jvm_args else 'false'}\n"
        "OverrideMemory=false\n"
        f"iconKey={slug}\n"
        f"name={pack['pack']['name']}\n"
        f"notes={pack['pack']['name']} v{version} (ATM10 {base['version']})\n"
    ).encode("utf-8")

    DIST_DIR.mkdir(parents=True, exist_ok=True)
    out_zip = DIST_DIR / f"{slug}-{version}-prism.zip"
    tmp_zip = out_zip.with_suffix(".zip.tmp")

    written: set[str] = set()

    def write_bytes(zout: zipfile.ZipFile, arcname: str, data: bytes) -> None:
        if arcname in written:
            return
        zout.writestr(arcname, data)
        written.add(arcname)

    def write_file(zout: zipfile.ZipFile, src: Path, arcname: str, compress: int) -> None:
        if arcname in written:
            return
        zout.write(src, arcname, compress_type=compress)
        written.add(arcname)

    with zipfile.ZipFile(base_zip, "r") as zin, zipfile.ZipFile(
        tmp_zip, "w", compression=zipfile.ZIP_DEFLATED, compresslevel=6
    ) as zout:
        write_bytes(zout, "instance.cfg", instance_cfg)
        write_bytes(
            zout,
            "mmc-pack.json",
            build_mmc_pack_json(pack["pack"]["minecraft_version"], pack["pack"]["neoforge_version"]),
        )
        if icon_path.exists():
            write_bytes(zout, f"{slug}.png", icon_path.read_bytes())

        # 1. Our custom overrides take highest precedence
        for rel, data in sorted(overrides.items()):
            write_bytes(zout, f"minecraft/{rel}", data)

        # 2. Extra client mods verified from .cache/mods/ (stored uncompressed — JARs are already ZIPs)
        for mod, path in extra_client_mods:
            write_file(zout, path, f"minecraft/mods/{mod['filename']}", zipfile.ZIP_STORED)

        # 3. Pristine ATM10 overrides from All-the-Mods-10-*.zip (config, kubejs, datapacks, cc-tweaked, etc.)
        for info in zin.infolist():
            if info.is_dir() or not info.filename.startswith("overrides/"):
                continue
            rel = info.filename[len("overrides/"):]
            if not rel:
                continue
            arc = f"minecraft/{rel}"
            if arc in written:
                continue
            data = zin.read(info.filename)
            compress = zipfile.ZIP_STORED if rel.endswith((".jar", ".zip", ".png", ".ogg")) else zipfile.ZIP_DEFLATED
            zout.writestr(arc, data, compress_type=compress)
            written.add(arc)

        # 4. Resolved CurseForge mods, resourcepacks, and shaderpacks from the local PrismLauncher base instance
        mc_base = prism_base / "minecraft"
        for subdir in ("mods", "resourcepacks", "shaderpacks"):
            src_dir = mc_base / subdir
            if not src_dir.is_dir():
                continue
            for p in sorted(src_dir.rglob("*")):
                if not p.is_file():
                    continue
                if subdir == "mods":
                    if p.name in extra_mod_filenames or p.name.lower().startswith(extra_mod_prefixes):
                        continue
                    if not p.name.endswith(".jar"):
                        continue
                rel = p.relative_to(mc_base).as_posix()
                arc = f"minecraft/{rel}"
                compress = zipfile.ZIP_STORED if p.suffix.lower() in (".jar", ".zip", ".png", ".ogg") else zipfile.ZIP_DEFLATED
                write_file(zout, p, arc, compress)

    tmp_zip.replace(out_zip)
    size_mb = out_zip.stat().st_size / (1024 * 1024)
    print(f"==> Native PrismLauncher zip ready: {out_zip} ({size_mb:.1f} MB)")
    return out_zip


def build_client_curseforge(pack: dict, version: str) -> Path:
    print(f"==> Building CurseForge bootstrap zip for {pack['pack']['name']} v{version}")
    base = pack["base"]
    base_zip = download(
        base["client_url"],
        CACHE_DIR / base["client_filename"],
        sha256=base.get("client_sha256"),
    )
    # Split client mods: CurseForge-indexed go into manifest.json (no PrismLauncher warning);
    # any without CurseForge IDs fall back to overrides/mods/.
    all_client_mods = [m for m in pack.get("mods", []) if m["side"] in {"both", "client"}]
    cf_client_mods = [
        m for m in all_client_mods if m.get("curseforge_project_id") and m.get("curseforge_file_id")
    ]
    bundled_client_mods = []
    for mod in all_client_mods:
        if not (mod.get("curseforge_project_id") and mod.get("curseforge_file_id")):
            dest = CACHE_DIR / "mods" / mod["filename"]
            download(mod["url"], dest, sha256=mod.get("sha256"), sha512=mod.get("sha512"))
            bundled_client_mods.append((mod, dest))

    overrides = collect_overrides(
        [ROOT / "overrides" / "common", ROOT / "overrides" / "client"],
        version,
        pack["pack"]["name"],
    )

    icon_path = ROOT / "assets" / "icon.png"
    overrides["servers.dat"] = build_servers_dat(
        pack["pack"]["server_name"],
        pack["pack"]["server_address"],
        icon_path if icon_path.exists() else None,
    )
    if icon_path.exists():
        overrides["icon.png"] = icon_path.read_bytes()

    DIST_DIR.mkdir(parents=True, exist_ok=True)
    out_zip = DIST_DIR / f"{pack['pack']['slug']}-{version}-client.zip"
    tmp_zip = out_zip.with_suffix(".zip.tmp")

    override_zip_paths = {f"overrides/{rel}" for rel in overrides}
    mod_zip_paths = {f"overrides/mods/{mod['filename']}" for mod, _ in bundled_client_mods}
    skip_from_base = {"manifest.json"} | override_zip_paths | mod_zip_paths

    with zipfile.ZipFile(base_zip, "r") as zin, zipfile.ZipFile(
        tmp_zip, "w", compression=zipfile.ZIP_DEFLATED, compresslevel=6
    ) as zout:
        manifest = json.loads(zin.read("manifest.json"))
        manifest["name"] = pack["pack"]["name"]
        manifest["version"] = f"{version} (ATM10 {base['version']})"
        manifest["author"] = pack["pack"]["author"]
        manifest["minecraft"]["recommendedRam"] = pack["pack"].get("recommended_ram_mb", 10240)
        existing_pids = {entry["projectID"] for entry in manifest.get("files", [])}
        for mod in cf_client_mods:
            if mod["curseforge_project_id"] not in existing_pids:
                manifest["files"].append(
                    {
                        "projectID": mod["curseforge_project_id"],
                        "fileID": mod["curseforge_file_id"],
                        "required": True,
                    }
                )
        zout.writestr("manifest.json", json.dumps(manifest, indent=2) + "\n")

        for info in zin.infolist():
            if info.filename in skip_from_base:
                continue
            data = zin.read(info.filename)
            zout.writestr(info, data)

        for rel, data in sorted(overrides.items()):
            zout.writestr(f"overrides/{rel}", data)

        for mod, path in bundled_client_mods:
            zout.write(path, f"overrides/mods/{mod['filename']}")

    tmp_zip.replace(out_zip)
    size_mb = out_zip.stat().st_size / (1024 * 1024)
    print(f"==> Client zip ready: {out_zip} ({size_mb:.1f} MB)")
    return out_zip


def build_server(pack: dict, version: str, out_dir: Path) -> Path:
    print(f"==> Building server directory for {pack['pack']['name']} v{version}")
    base = pack["base"]
    base_zip = download(
        base["server_url"],
        CACHE_DIR / base["server_filename"],
        sha256=base.get("server_sha256"),
    )
    server_mods = fetch_mods(pack, {"both", "server"})

    if out_dir.exists():
        shutil.rmtree(out_dir)
    out_dir.mkdir(parents=True, exist_ok=True)

    print(f"  [extract] {base_zip.name} -> {out_dir}")
    with zipfile.ZipFile(base_zip, "r") as zin:
        zin.extractall(out_dir)

    mods_dir = out_dir / "mods"
    mods_dir.mkdir(parents=True, exist_ok=True)
    for pattern in base.get("server_exclude_mods", []):
        for excluded in sorted(mods_dir.glob(pattern)):
            print(f"  [exclude] {excluded.name}")
            excluded.unlink()
    for mod, path in server_mods:
        shutil.copy2(path, mods_dir / mod["filename"])

    overrides = collect_overrides(
        [ROOT / "overrides" / "common", ROOT / "overrides" / "server"],
        version,
        pack["pack"]["name"],
    )
    for rel, data in overrides.items():
        target = out_dir / rel
        target.parent.mkdir(parents=True, exist_ok=True)
        target.write_bytes(data)

    icon_path = ROOT / "assets" / "icon.png"
    if icon_path.exists():
        shutil.copy2(icon_path, out_dir / "server-icon.png")

    (out_dir / ".itmc-pack-version").write_text(f"{version}\n", encoding="utf-8")
    print(f"==> Server directory ready: {out_dir}")
    return out_dir


def main() -> int:
    parser = argparse.ArgumentParser(description="Build ITMC ATM10 client and server artifacts.")
    sub = parser.add_subparsers(dest="cmd", required=True)
    p_cli = sub.add_parser("client", help="Build native PrismLauncher instance .zip (zero warnings, pre-filled JVM args)")
    p_cli.add_argument("--base-instance", type=Path, default=None, help="Path to local PrismLauncher base instance")
    sub.add_parser("client-cf", help="Build CurseForge-format .zip (used to bootstrap/update the local PrismLauncher base)")
    p_srv = sub.add_parser("server", help="Build server directory from ATM10 ServerFiles")
    p_srv.add_argument("--out", type=Path, default=BUILD_DIR / "server")
    sub.add_parser("all", help="Build both native PrismLauncher client .zip and server directory")

    args = parser.parse_args()
    pack = load_pack()
    version = os.environ.get("VERSION") or read_version()

    if args.cmd in ("client", "all"):
        build_prism_client(pack, version, getattr(args, "base_instance", None))
    if args.cmd == "client-cf":
        build_client_curseforge(pack, version)
    if args.cmd in ("server", "all"):
        out = getattr(args, "out", BUILD_DIR / "server")
        build_server(pack, version, out)
    return 0


if __name__ == "__main__":
    sys.exit(main())
