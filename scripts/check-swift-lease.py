"""Offline file-lease contract check. No account, editor launch or Apple SDK needed on Linux."""
from pathlib import Path
import fcntl
import os
import shutil
import sys
import subprocess
import tempfile

ROOT = Path(__file__).resolve().parents[1]
HEADER = ROOT / "macos/ApertureLease.h"
C = r'''#include "ApertureLease.h"

int main(int argc, char **argv) {
    if (argc != 2) return 64;
    return apertureEditorLeaseMatches(STDIN_FILENO, argv[1]) ? 0 : 1;
}
'''
SWIFT = r'''#if canImport(Darwin)
import Darwin
#else
import Glibc
#endif

let path = CommandLine.arguments[1]
guard path.withCString({ apertureEditorLeaseMatches(STDIN_FILENO, $0) }) else {
    exit(1)
}
exit(0)
'''


def verify(binary, work):
    def check(label, file, path, expected):
        result = subprocess.run([binary, path], stdin=file, timeout=5)
        if result.returncode != expected:
            raise RuntimeError(f"{label}: got {result.returncode}, expected {expected}")

    path = work / "editor.lock"
    alias = work / "link"
    alias.symlink_to(path)
    with path.open("w+b") as editor, path.open("ab") as rival, (work / "wrong").open("wb") as wrong:
        check("no lock yet", editor, path, 1)
        fcntl.flock(editor, fcntl.LOCK_SH | fcntl.LOCK_NB)
        check("shared only", editor, path, 1)
        fcntl.flock(editor, fcntl.LOCK_EX | fcntl.LOCK_NB)
        check("inherited description", editor, path, 0)
        check("other opener", rival, path, 1)
        check("unrelated descriptor", wrong, path, 1)
        check("missing name", editor, work / "absent", 1)
        check("not a regular file", subprocess.DEVNULL, Path(os.devnull), 1)
        check("symlink alias", editor, alias, 1)
        hardlink = work / "hardlink"
        os.link(path, hardlink)
        check("hardlinked file", editor, path, 1)
        hardlink.unlink()
        check("second use", editor, path, 0)
        try:
            fcntl.flock(rival, fcntl.LOCK_EX | fcntl.LOCK_NB)
        except BlockingIOError:
            pass
        else:
            raise RuntimeError("helper released the parent's lease")
        path.rename(work / "old")
        path.touch()
        check("changed named file", editor, path, 1)
    with (work / "old").open("ab") as next_editor:
        fcntl.flock(next_editor, fcntl.LOCK_EX | fcntl.LOCK_NB)
    print(f"{binary.name}: 11 descriptor cases, parent retention and release passed")


with tempfile.TemporaryDirectory(prefix="Aperture Lease ") as tmp:
    folder = Path(tmp)
    source = folder / "check.c"
    source.write_text(C)
    c_bin = folder / "lease-c"
    subprocess.run(["cc", "-std=gnu11", "-Wall", "-Wextra", "-Werror", "-O2",
                    "-I", str(HEADER.parent), source, "-o", c_bin], check=True)
    verify(c_bin, folder)
    swiftc = shutil.which("swiftc")
    if swiftc is None:
        raise SystemExit("No swiftc: C passed; Swift bridging not tested")
    if sys.platform.startswith("linux"):
        # Parse the unmodified Apple sources too. This is not SDK type checking.
        for source, flags in (("ApertureConfig.swift", []),
                              ("ApertureConfig.swift", ["-D", "APERTURE_CONFIG_TESTS"]),
                              ("ApertureSetupLauncher.swift", [])):
            subprocess.run([swiftc, "-frontend", "-parse", "-swift-version", "5",
                            "-target", "arm64-apple-macosx26.0", *flags, ROOT / "macos" / source],
                           check=True)
        print("arm64 macOS Swift syntax passed; Apple SDK not checked.")
    swift = folder / "check.swift"
    swift.write_text(SWIFT)
    swift_bin = folder / "lease-swift"
    subprocess.run([swiftc, "-swift-version", "5", "-O", "-import-objc-header", HEADER,
                    swift, "-o", swift_bin], check=True)
    swift_dir = folder / "swift"
    swift_dir.mkdir()
    verify(swift_bin, swift_dir)
