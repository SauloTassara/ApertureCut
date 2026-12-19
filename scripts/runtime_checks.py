"""Pin the public runtime archive before extraction and the ARM64 code in the delivered ZIP."""
from hashlib import sha256
import json
from pathlib import Path
import re
import struct
import sys
from zipfile import ZipFile

ROOT = Path(__file__).resolve().parents[1]


def locked():
    return json.loads((ROOT / "tunnel.lock.json").read_bytes())


def source_ids():
    """The checked-in locks, not copies in the build script, select the two inputs."""
    pin = json.loads((ROOT / "upstreams.lock.json").read_bytes())["filmcraft"]["commit"]
    lock = locked()
    version = lock["version"]
    asset = f"tunnel-client-{version}-darwin-arm64.zip"
    url = f"https://github.com/openai/tunnel-client/releases/download/{version}/{asset}"
    if (not re.fullmatch(r"[0-9a-f]{40}", pin) or not re.fullmatch(r"v[0-9]+[.][0-9]+[.][0-9]+", version)
            or lock["asset"] != asset or lock["url"] != url):
        raise ValueError("Invalid FilmCraft pin or official tunnel runtime URL")
    return pin, asset, url


# Apple's mach-o/loader.h: LOAD, LOAD_WEAK, REEXPORT, LAZY_LOAD, LOAD_UPWARD.
DYLIB_LOADS = {0xC, 0x80000018, 0x8000001F, 0x20, 0x80000023}


def check_dylib(command, name):
    """Validate the install name itself, not otool's human-readable output."""
    if len(command) < 24:
        raise ValueError(f"truncated dylib command in {name}")
    # Both dylib_command and macOS 15+ dylib_use_command store nameoff here.
    start, = struct.unpack_from("<I", command, 8)
    end = command.find(b"\0", start)
    if start < 24 or end <= start:
        raise ValueError(f"invalid dylib name in {name}")
    path = command[start:end].decode("utf-8")
    if any(part in ("", ".", "..") for part in path.removeprefix("/").split("/")):
        raise ValueError(f"invalid library path in {name}: {path!r}")
    if not (path.startswith(("/System/Library/", "/usr/lib/"))
            or re.fullmatch(r"@rpath/libswift[A-Za-z0-9_.+-]+\.dylib", path)):
        raise ValueError(f"unexpected non-system library in {name}: {path!r}")


TARGET_MAJOR = 26


def arm_code(data, name, *, minimum=None):
    """Hash Mach-O __text: unlike a whole-file digest it survives ad-hoc bundle signing."""
    magic, cpu, _, kind, count, cmd_bytes, _, _ = struct.unpack_from("<8I", data)
    if (magic, cpu, kind) != (0xFEEDFACF, 0x0100000C, 2) or 32 + cmd_bytes > len(data):
        raise ValueError(f"{name} is not a thin ARM64 Mach-O executable")
    offset = 32
    code = []
    mac_target = None
    linked = False
    for _ in range(count):
        command, size = struct.unpack_from("<II", data, offset)
        if size < 8 or offset + size > 32 + cmd_bytes:
            raise ValueError(f"invalid load command in {name}")
        if command in DYLIB_LOADS:
            check_dylib(data[offset:offset + size], name)
            linked = True
        if command == 0x32:  # LC_BUILD_VERSION
            if size < 24 or mac_target is not None:
                raise ValueError(f"invalid or duplicate LC_BUILD_VERSION in {name}")
            platform, minos = struct.unpack_from("<II", data, offset + 8)
            if platform != 1 or not minos:
                raise ValueError(f"invalid macOS build version in {name}")
            mac_target = minos
        if command == 0x19:  # LC_SEGMENT_64
            sections, = struct.unpack_from("<I", data, offset + 64)
            if 72 + sections * 80 > size:
                raise ValueError(f"invalid section table in {name}")
            for i in range(sections):
                section, segment, _, length, start = struct.unpack_from("<16s16sQQI", data, offset + 72 + i * 80)
                if section.rstrip(b"\0") == b"__text" and segment.rstrip(b"\0") == b"__TEXT":
                    if not length or start + length > len(data):
                        raise ValueError(f"invalid executable section in {name}")
                    code.append(sha256(data[start:start + length]).hexdigest())
        offset += size
    if not linked:
        raise ValueError(f"no dynamic libraries in {name}")
    if len(code) != 1 or offset != 32 + cmd_bytes:
        raise ValueError(f"missing or ambiguous executable section in {name}")
    if mac_target is None or mac_target > TARGET_MAJOR << 16:
        raise ValueError(f"{name}: missing macOS target or requires newer than {TARGET_MAJOR}.0")
    if minimum is not None and mac_target != minimum << 16:
        raise ValueError(f"unexpected deployment target for {name}: {mac_target}")
    return code[0]


def check_manifest(data, lock):
    manifest = json.loads(data)
    if (sha256(data).hexdigest() != lock["manifest_sha256"]
            or "darwin/arm64" not in manifest["platforms"]
            or manifest["module_path"] != "github.com/cloudflare/cloudflared"
            or manifest["release_commit"] != lock["cloudflared_commit"]
            or manifest["version"] != lock["cloudflared_version"]):
        raise ValueError("unexpected cloudflared companion manifest")


def check_source(path):
    lock = locked()
    if (path.name != lock["asset"] or path.stat().st_size != lock["bytes"]
            or sha256(path.read_bytes()).hexdigest() != lock["sha256"]):
        raise ValueError("tunnel runtime archive differs from the pinned asset")
    with ZipFile(path) as archive:
        expected = {"cloudflared-manifest.json", "LICENSE", "NOTICE", "tunnel-client", "cloudflared",
                    path.stem + ".spdx.json", path.stem + "-licenses.txt"}
        if sorted(archive.namelist()) != sorted(expected):
            raise ValueError("unexpected tunnel runtime package layout")
        check_manifest(archive.read("cloudflared-manifest.json"), lock)
        for name in ("tunnel-client", "cloudflared"):
            data = archive.read(name)
            pin = lock["executables"][name]
            if sha256(data).hexdigest() != pin["sha256"] or arm_code(data, name) != pin["text_sha256"]:
                raise ValueError(f"unexpected original ARM64 binary: {name}")
    print(f"Verified OpenAI {lock['version']} darwin/arm64, companion {lock['cloudflared_version']} and manifest.")


if __name__ == "__main__":
    if sys.argv[1:] == ["--source-ids"]:
        print(*source_ids())
    elif len(sys.argv) == 3 and sys.argv[1] == "--check-dylibs":
        binary = Path(sys.argv[2])
        arm_code(binary.read_bytes(), binary.name)
        print(f"Verified linked libraries: {binary.name}")
    else:
        check_source(Path(sys.argv[1]))
