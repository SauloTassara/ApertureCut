"""Verify delivery of the two staged macOS bundles, not just a successful ditto exit."""
from hashlib import sha256
from pathlib import Path
import sys
from zipfile import ZipFile


def digest(reader):
    result = sha256()
    for chunk in iter(lambda: reader.read(1024 * 1024), b""):
        result.update(chunk)
    return result.digest()


def verify(folder, archive):
    editor = "ApertureCut.app/Contents"
    setup = "ApertureCut MCP Setup.app/Contents"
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
        "Licenses/OpenAI-Tunnel/tunnel-client-v0.0.22-darwin-arm64-licenses.txt",
        "Licenses/OpenAI-Tunnel/tunnel-client-v0.0.22-darwin-arm64.spdx.json",
    ))
    with ZipFile(archive) as bundle_zip:
        names = bundle_zip.namelist()
        if any(Path(value).name == "aperture-config-tests" for value in names):
            raise ValueError("The test-only configuration writer must not ship")
        for item in sorted(files):
            local = folder / item
            member = "ApertureCut/" + item
            if names.count(member) != 1 or local.is_symlink() or not local.is_file() or not local.stat().st_size:
                raise ValueError(f"Missing, empty or ambiguous package entry: {item}")
            with local.open("rb") as expected, bundle_zip.open(member) as actual:
                if digest(expected) != digest(actual):
                    raise ValueError(f"ZIP differs from staged bundle: {item}")
    print(f"Verified {len(files)} required ZIP entries against the staged apps.")


if __name__ == "__main__":
    verify(Path(sys.argv[1]), Path(sys.argv[2]))
