"""Offline Mach-O dependency policy tests. No Xcode, compiler or bundle required."""
from hashlib import sha256
import struct
from runtime_checks import arm_code


def fixture(kind, path, *, modern=False, target=26 << 16):
    # One section of surrogate code, one build command, one load command.
    begin = 28 if modern else 24
    size = (begin + len(path) + 7) & ~7
    load = struct.pack("<6I", kind, size, begin, 0x1A741800 if modern else 0, 0, 0)
    load = (load.ljust(begin, b"\0") + path).ljust(size, b"\0")
    build = struct.pack("<6I", 0x32, 24, 1, target, (26 << 16) + (5 << 8), 0)
    commands = 152 + len(build) + len(load)
    header = struct.pack("<8I", 0xFEEDFACF, 0x0100000C, 0, 2, 3, commands, 0, 0)
    segment = struct.pack("<II16sQQQQiiII", 0x19, 152, b"__TEXT", 0, 0, 0, 0, 0, 0, 1, 0)
    section = struct.pack("<16s16sQQI", b"__text", b"__TEXT", 0, 4, 32 + commands).ljust(80, b"\0")
    return header + segment + section + build + load + b"test"


def check(sample, allowed):
    try:
        digest = arm_code(sample, "ApertureCut Sample", minimum=26)
    except ValueError:
        if allowed:
            raise
    else:
        if not allowed or digest != sha256(b"test").hexdigest():
            raise RuntimeError("incorrect dependency decision or changed code digest")


if __name__ == "__main__":
    for cmd in (0xC, 0x80000018, 0x8000001F, 0x20, 0x80000023):
        check(fixture(cmd, b"/usr/lib/libSystem.B.dylib\0"), True)
        check(fixture(cmd, b"/opt/homebrew/lib/libextra.dylib\0"), False)
    check(fixture(0xC, b"/System/Library/Frameworks/AppKit.framework/Versions/C/AppKit\0", modern=True), True)
    check(fixture(0x80000018, b"@rpath/libswift_Concurrency.dylib\0", modern=True), True)
    for path in (b"@rpath/libother.dylib\0", b"@rpath/libswift/sub/lib.dylib\0",
                 b"/usr/local/lib/a.dylib\0", b"/Users/Local Build/a.dylib\0",
                 b"/usr/lib/../local/lib/a.dylib\0", b"", b"/usr/lib"):
        check(fixture(0xC, path), False)
    lib = b"/usr/lib/libSystem.B.dylib\0"
    for version in (26 << 16 | 5 << 8, 27 << 16):
        check(fixture(0xC, lib, target=version), False)
    older = fixture(0xC, lib, target=13 << 16)
    check(older, False)
    arm_code(older, "pinned runtime")
    try:
        arm_code(fixture(0xC, lib, target=27 << 16), "future runtime")
    except ValueError:
        pass
    else:
        raise RuntimeError("incompatible runtime accepted")
    print("Mach-O checks: 19 dependency and 5 deployment cases passed.")
