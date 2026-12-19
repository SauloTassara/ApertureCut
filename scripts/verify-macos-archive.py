"""Verify delivery of the two staged macOS bundles, not just a successful ditto exit."""
from hashlib import sha256
from pathlib import Path
import plistlib
import sys
from runtime_checks import ROOT, TARGET_MAJOR, arm_code, check_manifest, locked
from zipfile import ZipFile


def digest(reader):
    result = sha256()
    for chunk in iter(lambda: reader.read(1024 * 1024), b""):
        result.update(chunk)
    return result.digest()


def verify(folder, archive):
    editor = "ApertureCut.app/Contents"
    setup = "ApertureCut MCP Setup.app/Contents"
    lock = locked()
    stem = Path(lock["asset"]).stem
    files = {
        f"{editor}/MacOS/{name}" for name in (
            "ApertureCut", "aperture-config", "premiere-relay", "tunnel-client", "cloudflared"
        )
    }
    files.add(f"{setup}/MacOS/aperture-mcp-setup")
    for bundle in (editor, setup):
        files.update(f"{bundle}/{name}" for name in (
            "Info.plist", "Resources/ApertureCut.icns", "Resources/NOTICE",
            "Resources/Licenses/FilmCraft/NOTICE", "Resources/Licenses/FilmCraft/LICENSE-MIT",
            "Resources/Licenses/FilmCraft/LICENSE-APACHE", "Resources/Licenses/FilmCraft/assets/app-icon/LICENSE.txt",
        ))
    files.update(f"{editor}/Resources/{name}" for name in (
        "upstreams.lock.json", "tunnel.lock.json", "Licenses/README.txt",
        "Licenses/Palmier-Pro/LICENSE", "Licenses/FilmCraft/ATTRIBUTION.md",
        "Licenses/FilmCraft/assets/fonts/OFL-Inter.txt",
        "Licenses/FilmCraft/assets/fonts/OFL-JetBrainsMono.txt",
        "Licenses/FilmCraft/assets/fonts/OFL-NotoSerif.txt",
        "Licenses/OpenAI-Tunnel/LICENSE", "Licenses/OpenAI-Tunnel/NOTICE",
        "Licenses/OpenAI-Tunnel/cloudflared-manifest.json",
        f"Licenses/OpenAI-Tunnel/{stem}-licenses.txt",
        f"Licenses/OpenAI-Tunnel/{stem}.spdx.json",
    ))
    with ZipFile(archive) as bundle_zip:
        names = bundle_zip.namelist()
        if any(Path(value).name == "aperture-config-tests" for value in names):
            raise ValueError("The test-only configuration writer must not ship")
        if any(name.endswith(("/mcp-settings.json", "/operations.jsonl", "/editor.lock")) for name in names):
            raise ValueError("Private runtime state must not ship")
        for item in sorted(files):
            member = "ApertureCut/" + item
            if names.count(member) != 1 or not bundle_zip.getinfo(member).file_size:
                raise ValueError(f"Missing, empty or ambiguous package entry: {item}")
            if folder is not None:
                local = folder / item
                if local.is_symlink() or not local.is_file():
                    raise ValueError(f"Missing regular staged file: {item}")
                with local.open("rb") as expected, bundle_zip.open(member) as actual:
                    if digest(expected) != digest(actual):
                        raise ValueError(f"ZIP differs from staged bundle: {item}")
            else:
                # Force decompression/CRC for every required downloaded entry.
                with bundle_zip.open(member) as reader:
                    digest(reader)
            if "/MacOS/" in item:
                name = item.rsplit("/", 1)[1]
                runtime = lock["executables"].get(name)
                text = arm_code(bundle_zip.read(member), name, minimum=None if runtime else TARGET_MAJOR)
                if runtime and runtime["text_sha256"] != text:
                    raise ValueError(f"Bundled code differs from official runtime: {name}")
            elif item.endswith("/Info.plist"):
                info = plistlib.loads(bundle_zip.read(member))
                if info.get("LSMinimumSystemVersion") != f"{TARGET_MAJOR}.0" or info.get("LSArchitecturePriority") != ["arm64"]:
                    raise ValueError(f"Wrong system or architecture target: {item}")
                if item.rsplit("/", 1)[0] + "/MacOS/" + info["CFBundleExecutable"] not in files:
                    raise ValueError(f"Invalid executable name in {item}")
            elif item.endswith(".lock.json") and bundle_zip.read(member) != (ROOT / Path(item).name).read_bytes():
                raise ValueError(f"Different build manifest: {item}")
            elif item.endswith("cloudflared-manifest.json"):
                check_manifest(bundle_zip.read(member), lock)
    print(f"Verified {len(files)} ZIP entries, six ARM64 programs, deployment targets and signed runtime code.")


if __name__ == "__main__":
    verify(None if sys.argv[1] == "--standalone" else Path(sys.argv[1]), Path(sys.argv[2]))
