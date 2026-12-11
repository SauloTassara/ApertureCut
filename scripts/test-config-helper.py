"""macOS acceptance checks for the Keychain-free Swift MCP config helper and GUI launcher."""
import fcntl
import http.server
import json
import os
import select
import shlex
import shutil
import time
from pathlib import Path
import stat
import subprocess
import sys
import tempfile
import threading

SYNTHETIC_KEY_A = "syn_test_runtime_key_alpha_9001"
SYNTHETIC_KEY_B = "syn_test_runtime_key_bravo_9002"


def assert_no_secrets(text: str, extra_secrets=()):
    for secret in (SYNTHETIC_KEY_A, SYNTHETIC_KEY_B, *extra_secrets):
        if secret and secret in text:
            raise RuntimeError("secret leaked into command output")


def write_request(directory: Path, name: str, payload: dict) -> Path:
    target = directory / name
    target.write_text(json.dumps(payload), encoding="utf-8")
    os.chmod(target, 0o600)
    return target


def run_helper(args, *, env, stdin=subprocess.DEVNULL):
    return subprocess.run(
        args,
        stdin=stdin,
        stdout=subprocess.PIPE,
        stderr=subprocess.PIPE,
        text=True,
        timeout=20,
        env=env,
    )


def test_local_relay(helper, env, expected_token):
    """Exercise actual stdio initialize, not a cloud login or a live tools scan."""
    relay = Path(helper).with_name("premiere-relay")
    request = {"jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {
        "protocolVersion": "2025-06-18", "capabilities": {},
        "clientInfo": {"name": "ApertureCut-offline-test", "version": "1.0"},
    }}
    with subprocess.Popen([str(relay)], env=env, stdin=subprocess.PIPE, stdout=subprocess.PIPE,
                          stderr=subprocess.PIPE, text=True) as proc:
        try:
            proc.stdin.write(json.dumps(request) + "\n")
            proc.stdin.flush()
            if not select.select([proc.stdout], [], [], 15)[0]:
                raise RuntimeError("stdio relay initialize timed out")
            response = proc.stdout.readline()
            assert_no_secrets(response, (expected_token,))
            reply = json.loads(response)
            if (reply.get("id") != 1 or reply["result"]["serverInfo"]["name"] != "Premiere"
                    or "tools" not in reply["result"]["capabilities"]):
                raise RuntimeError("unexpected stdio initialization result")
            notice = '{"jsonrpc":"2.0","method":"notifications/initialized"}\n'
            stdout, stderr = proc.communicate(notice, timeout=15)
            assert_no_secrets(stdout + stderr, (expected_token,))
            if proc.returncode != 0:
                raise RuntimeError("relay did not stop cleanly at EOF")
        finally:
            if proc.poll() is None:
                proc.kill()
                proc.wait()


def test_tunnel_supervisor(helper, env, work, support, expected_token):
    """Use a disposable copy of the signed Swift helper with a strictly offline child."""
    fake = work / "Synthetic MCP"
    fake.mkdir(mode=0o700)
    supervisor = fake / "aperture-config"
    shutil.copy2(helper, supervisor)
    status = support / "editor/Logs/tunnel-status.txt"
    cmd = [str(supervisor), "--tunnel-supervise"]
    missing = run_helper(cmd, env=env)
    assert_no_secrets(missing.stdout + missing.stderr, (expected_token,))
    if missing.returncode != 1 or "bundled companion missing" not in status.read_text():
        raise RuntimeError("supervisor did not diagnose missing companion")
    companion = fake / "cloudflared"
    companion.write_text("#!/bin/sh\nexit 99\n")
    companion.chmod(0o700)
    missing = run_helper(cmd, env=env)
    assert_no_secrets(missing.stdout + missing.stderr, (expected_token,))
    if missing.returncode != 1 or "bundled client missing" not in status.read_text():
        raise RuntimeError("supervisor did not diagnose missing client")

    # Only synthetic data is available to this child. No network calls; no token in arguments.
    client = fake / "tunnel-client"
    fixture = fake / "client.py"
    client.write_text("#!/bin/sh\nexec " + shlex.quote(sys.executable) + " -I -B "
                      + shlex.quote(str(fixture)) + ' "$@"\n')
    client.chmod(0o700)
    fixture.write_text(r'''
import json, os, stat, sys, time
from pathlib import Path
here = Path(__file__).parent
argv = sys.argv[1:]
def value(key):
    return argv[argv.index(key) + 1]
home = Path(os.environ["HOME"])
settings = json.loads((home / "Library/Application Support/ApertureCut/mcp-settings.json").read_text())
assert os.environ["CONTROL_PLANE_API_KEY"] == settings["runtimeKey"]
assert os.environ["APERTURE_AUTH"] == "Bearer " + settings["localBearer"]
assert "APERTURE_UNRELATED_TEST" not in os.environ
assert not any(any(settings[k] in arg for k in ("runtimeKey", "localBearer")) for arg in argv)
assert argv[0] == "run" and "--cloudflared.managed" in argv
assert value("--control-plane.tunnel-id") == "tun_synthetic_01"
assert Path(value("--cloudflared.path")).samefile(here / "cloudflared")
assert value("--mcp.server-url") == "http://127.0.0.1:19790/mcp"
assert value("--mcp.extra-headers") == value("--mcp.discovery-extra-headers") == "Authorization: env:APERTURE_AUTH"
assert value("--health.listen-addr") == "127.0.0.1:0"
config = Path(value("--config"))
assert Path(value("--health.url-file")).parent == config.parent
assert stat.S_IMODE(config.parent.stat().st_mode) == 0o700
assert stat.S_IMODE(config.stat().st_mode) == 0o600 and config.read_text().strip() == "{}"
if (here / "stop-early").is_file():
    sys.exit(17)
(here / "started").write_text(str(config))
time.sleep(25)
''', encoding="utf-8")
    for early in (False, True):
        if early:
            (fake / "stop-early").touch()
        with subprocess.Popen(cmd, env=dict(env, APERTURE_UNRELATED_TEST="absent-in-child"),
                              stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.PIPE,
                              text=True) as proc:
            try:
                if early:
                    # Keep stdin open: this must be a child failure, not application shutdown.
                    proc.wait(timeout=15)
                else:
                    end = time.monotonic() + 15
                    while time.monotonic() < end and proc.poll() is None:
                        if (fake / "started").is_file() and status.read_text().rstrip().endswith(" not ready"):
                            break
                        time.sleep(0.05)
                    else:
                        raise RuntimeError("offline tunnel invocation did not reach unready state")
                out, err = proc.communicate(timeout=12)
                final = status.read_text()
                assert_no_secrets(out + err + final, (expected_token,))
                if stat.S_IMODE(status.stat().st_mode) != 0o600:
                    raise RuntimeError("unsafe diagnostics permissions")
                if early:
                    if proc.returncode != 1 or "unexpected exit code 17" not in final:
                        raise RuntimeError("supervisor reported unexpected child exit as success")
                elif proc.returncode != 0 or " stopped" not in final or Path((fake / "started").read_text()).exists():
                    raise RuntimeError("unclean tunnel shutdown or leftover temporary config")
            finally:
                if proc.poll() is None:
                    proc.kill()
                    proc.wait()


helper = os.path.abspath(sys.argv[1])
launcher = os.path.abspath(sys.argv[2])
writer = os.path.abspath(sys.argv[3])
if os.path.samefile(helper, writer):
    raise RuntimeError("test writer cannot be the shipping configuration helper")

# 1. Fresh install missing config returns exit 2; lease enforced on every write; roundtrip & permissions.
with tempfile.TemporaryDirectory() as home, tempfile.TemporaryDirectory() as work_raw:
    work = Path(work_raw)
    media_dir = work / "ApprovedMedia"
    media_dir.mkdir(mode=0o700)
    real_media_dir = os.path.realpath(media_dir)

    env = dict(os.environ, HOME=home, APERTURE_LANG="en")

    # Missing config -> exit 2 for both --load and --local-token.
    for flag in ("--load", "--local-token"):
        missing = run_helper([helper, flag], env=env)
        if missing.returncode != 2:
            raise RuntimeError(f"{flag} on fresh HOME returned {missing.returncode}, expected 2")

    no_config = run_helper([str(Path(helper).with_name("premiere-relay"))], env=env)
    if no_config.returncode != 1 or "enable local Premiere MCP first" not in no_config.stderr:
        raise RuntimeError("relay did not explain how to enable local MCP")
    support_dir = Path(home, "Library/Application Support/ApertureCut")
    support_dir.parent.mkdir(parents=True, mode=0o700)
    support_dir.mkdir(mode=0o700)
    os.chmod(Path(home, "Library"), 0o700)
    os.chmod(Path(home, "Library/Application Support"), 0o700)
    os.chmod(support_dir, 0o700)

    lock_path = support_dir / "editor.lock"
    settings_path = support_dir / "mcp-settings.json"

    req_initial = write_request(
        work,
        "req_initial.json",
        {
            "localEnabled": True,
            "access": "project",
            "approvedRoots": [str(media_dir)],
            "tunnelEnabled": True,
            "tunnelId": "tun_synthetic_01",
            "runtimeKey": SYNTHETIC_KEY_A,
            "rotateToken": False,
        },
    )

    with lock_path.open("w") as lease, lock_path.open("w") as unheld:
        # The helper checks an inherited lease. It must not create its own.
        no_lease = run_helper([writer, "--apply-settings-file", str(req_initial)], env=env, stdin=lease)
        if no_lease.returncode != 1 or settings_path.exists():
            raise RuntimeError("an unlocked editor.lock was treated as a lease")
        assert_no_secrets(no_lease.stdout + no_lease.stderr)
        fcntl.flock(lease, fcntl.LOCK_EX | fcntl.LOCK_NB)

        # Verify --check-config-lease.
        for fd, expected in ((lease, 0), (unheld, 1), (subprocess.DEVNULL, 1)):
            chk = run_helper([helper, "--check-config-lease"], env=env, stdin=fd)
            if chk.returncode != expected:
                raise RuntimeError(f"--check-config-lease returned {chk.returncode}, expected {expected}")

        # Even with a real lease, the shipping binary must not recognize the test writer.
        absent = run_helper([helper, "--apply-settings-file", str(req_initial)], env=env, stdin=lease)
        if absent.returncode != 64 or settings_path.exists():
            raise RuntimeError("synthetic writer present in the shipping binary")
        assert_no_secrets(absent.stdout + absent.stderr)

        # Every write MUST reject missing or unlocked lease without creating mcp-settings.json.
        for bad_fd in (unheld, subprocess.DEVNULL):
            denied = run_helper([writer, "--apply-settings-file", str(req_initial)], env=env, stdin=bad_fd)
            if denied.returncode == 0:
                raise RuntimeError("--apply-settings-file succeeded without holding editor lease")
            assert_no_secrets(denied.stdout + denied.stderr)
            if settings_path.exists():
                raise RuntimeError("mcp-settings.json created despite missing editor lease")

        # Valid write with active editor lease.
        applied = run_helper([writer, "--apply-settings-file", str(req_initial)], env=env, stdin=lease)
        if applied.returncode != 0:
            raise RuntimeError(f"initial apply failed: {applied.stderr}")
        assert_no_secrets(applied.stdout + applied.stderr)

        # Verify directory 0700, regular file 0600, no temp files left behind.
        dir_st = os.lstat(support_dir)
        if not stat.S_ISDIR(dir_st.st_mode) or stat.S_IMODE(dir_st.st_mode) != 0o700:
            raise RuntimeError(f"unexpected support_dir mode: {oct(dir_st.st_mode)}")

        leftover_tmps = [p.name for p in support_dir.iterdir() if p.name.startswith(".mcp-settings.json.tmp.")]
        if leftover_tmps:
            raise RuntimeError(f"temporary files not cleaned up: {leftover_tmps}")

        file_st = os.lstat(settings_path)
        if (
            not stat.S_ISREG(file_st.st_mode)
            or stat.S_IMODE(file_st.st_mode) != 0o600
            or file_st.st_nlink != 1
            or file_st.st_uid != os.geteuid()
        ):
            raise RuntimeError(f"unexpected mcp-settings.json stat: mode={oct(file_st.st_mode)} nlink={file_st.st_nlink}")

        disk_data = json.loads(settings_path.read_text(encoding="utf-8"))
        token_1 = disk_data["localBearer"]
        if len(token_1) != 64 or any(c not in "0123456789abcdef" for c in token_1):
            raise RuntimeError("generated localBearer is not 64 lowercase hex chars")
        if disk_data["runtimeKey"] != SYNTHETIC_KEY_A or disk_data["tunnelId"] != "tun_synthetic_01":
            raise RuntimeError("tunnel credentials not persisted as expected")
        if disk_data["approvedRoots"] != [real_media_dir]:
            raise RuntimeError(f"approvedRoots mismatch: {disk_data['approvedRoots']} != {[real_media_dir]}")

        # Roundtrip --load (must omit runtimeKey) and --local-token.
        loaded = run_helper([helper, "--load"], env=env)
        if loaded.returncode != 0:
            raise RuntimeError(f"--load failed: {loaded.stderr}")
        assert_no_secrets(loaded.stdout + loaded.stderr)
        runtime_view = json.loads(loaded.stdout)
        if "runtimeKey" in runtime_view:
            raise RuntimeError("--load exposed runtimeKey in RuntimeSettings output")
        if runtime_view["localBearer"] != token_1 or runtime_view["access"] != "project":
            raise RuntimeError("RuntimeSettings mismatch on --load")

        tok_res = run_helper([helper, "--local-token"], env=env)
        if tok_res.returncode != 0 or tok_res.stdout.strip() != token_1:
            raise RuntimeError("--local-token did not match saved localBearer")

        test_local_relay(helper, env, token_1)
        test_tunnel_supervisor(helper, env, work, support_dir, token_1)
        print("Passed: relay stdio initialize/EOF and offline supervisor launch, argv, readiness and exit checks.")

        # A disconnected volume fails closed. Reconnecting does not rewrite any settings.
        original = settings_path.read_bytes()
        offline = work / "OfflineMedia"
        media_dir.rename(offline)
        try:
            missing_root = run_helper([helper, "--load"], env=env)
            if missing_root.returncode != 1 or settings_path.read_bytes() != original:
                raise RuntimeError("disconnected media folder was silently accepted or settings changed")
            assert_no_secrets(missing_root.stdout + missing_root.stderr, (token_1,))
            # Saving the previous selection must not silently authorize a changed target.
            os.symlink(offline, media_dir)
            try:
                redirected = run_helper([helper, "--load"], env=env)
                old = json.loads(req_initial.read_text(encoding="utf-8"))
                old["approvedRoots"] = [real_media_dir]
                request = write_request(work, "req_previous_root.json", old)
                resave = run_helper([writer, "--apply-settings-file", str(request)], env=env, stdin=lease)
                if redirected.returncode != 1 or resave.returncode != 1 or settings_path.read_bytes() != original:
                    raise RuntimeError("redirected media folder was accepted or settings changed")
                assert_no_secrets(redirected.stdout + redirected.stderr + resave.stdout + resave.stderr, (token_1,))
            finally:
                media_dir.unlink()
        finally:
            offline.rename(media_dir)
        if run_helper([helper, "--load"], env=env).returncode != 0:
            raise RuntimeError("settings did not recover when the media folder came back")

        # 2. Retain runtimeKey & token when tunnelId and scope are unchanged and runtimeKey input is empty.
        req_retain = write_request(
            work,
            "req_retain.json",
            {
                "localEnabled": True,
                "access": "project",
                "approvedRoots": [str(media_dir)],
                "tunnelEnabled": True,
                "tunnelId": "tun_synthetic_01",
                "runtimeKey": "",
                "rotateToken": False,
            },
        )
        retain_res = run_helper([writer, "--apply-settings-file", str(req_retain)], env=env, stdin=lease)
        if retain_res.returncode != 0:
            raise RuntimeError(f"same-tunnelId key retention failed: {retain_res.stderr}")
        disk_retained = json.loads(settings_path.read_text(encoding="utf-8"))
        if disk_retained["runtimeKey"] != SYNTHETIC_KEY_A:
            raise RuntimeError("runtimeKey was not retained for unchanged tunnelId")
        if disk_retained["localBearer"] != token_1:
            raise RuntimeError("localBearer rotated unexpectedly when scope did not change")

        # 3. Explicit token rotation rotates localBearer while preserving retained runtimeKey for same tunnelId.
        req_rotate = write_request(
            work,
            "req_rotate.json",
            {
                "localEnabled": True,
                "access": "project",
                "approvedRoots": [str(media_dir)],
                "tunnelEnabled": True,
                "tunnelId": "tun_synthetic_01",
                "runtimeKey": "",
                "rotateToken": True,
            },
        )
        rot_res = run_helper([writer, "--apply-settings-file", str(req_rotate)], env=env, stdin=lease)
        if rot_res.returncode != 0:
            raise RuntimeError(f"token rotation failed: {rot_res.stderr}")
        disk_rotated = json.loads(settings_path.read_text(encoding="utf-8"))
        token_2 = disk_rotated["localBearer"]
        if token_2 == token_1 or len(token_2) != 64:
            raise RuntimeError("localBearer did not rotate on rotateToken=True")
        if disk_rotated["runtimeKey"] != SYNTHETIC_KEY_A:
            raise RuntimeError("runtimeKey lost during local token rotation")

        # 4. Changing tunnelId MUST NOT retain previous runtimeKey.
        req_changed_id_missing_key = write_request(
            work,
            "req_changed_id_missing_key.json",
            {
                "localEnabled": True,
                "access": "project",
                "approvedRoots": [str(media_dir)],
                "tunnelEnabled": True,
                "tunnelId": "tun_synthetic_02",
                "runtimeKey": "",
                "rotateToken": False,
            },
        )
        rejected_change = run_helper(
            [writer, "--apply-settings-file", str(req_changed_id_missing_key)],
            env=env,
            stdin=lease,
        )
        if rejected_change.returncode == 0:
            raise RuntimeError("changing tunnelId with empty runtimeKey and tunnelEnabled=True must fail")
        assert_no_secrets(rejected_change.stdout + rejected_change.stderr, (token_2,))

        # Measure the real encoder output, not an assumed JSON field order or spacing.
        # ASCII padding adds exactly one byte per character; include a multibyte prefix.
        seed = json.loads(req_initial.read_text(encoding="utf-8"))
        seed["runtimeKey"] += "映像"
        req_sample = write_request(work, "req_sample.json", seed)
        sample = run_helper([writer, "--apply-settings-file", str(req_sample)], env=env, stdin=lease)
        assert_no_secrets(sample.stdout + sample.stderr, (token_1, token_2))
        padding = 65_536 - settings_path.stat().st_size
        if sample.returncode != 0 or padding <= 0:
            raise RuntimeError("unexpected size of synthetic settings")
        seed["runtimeKey"] += "x" * padding
        # The final LF belongs to the 64 KiB budget.
        req_limit = write_request(work, "req_limit.json", seed)
        limit = run_helper([writer, "--apply-settings-file", str(req_limit)], env=env, stdin=lease)
        assert_no_secrets(limit.stdout + limit.stderr, (token_1, token_2))
        if limit.returncode != 0 or settings_path.stat().st_size != 65_536:
            raise RuntimeError("writer did not accept exactly 65,536 serialized bytes")
        at_limit = settings_path.read_bytes()
        if not at_limit.endswith(b"\n") or run_helper([helper, "--load"], env=env).returncode != 0:
            raise RuntimeError("shipping reader rejected the boundary-sized file")
        seed["runtimeKey"] += "x"
        req_over = write_request(work, "req_over.json", seed)
        over = run_helper([writer, "--apply-settings-file", str(req_over)], env=env, stdin=lease)
        assert_no_secrets(over.stdout + over.stderr, (token_1, token_2))
        if over.returncode != 1 or "64 KiB" not in over.stderr or settings_path.read_bytes() != at_limit:
            raise RuntimeError("oversized settings did not preserve the last valid file")
        if any(support_dir.glob(".mcp-settings.json.tmp.*")):
            raise RuntimeError("oversized settings left a temporary file behind")
        restore = run_helper([writer, "--apply-settings-file", str(req_initial)], env=env, stdin=lease)
        if restore.returncode != 0:
            raise RuntimeError("failed to restore small synthetic configuration")
        assert_no_secrets(restore.stdout + restore.stderr, (token_1, token_2))

        # Changing tunnelId with tunnelEnabled=False clears the old runtimeKey.
        req_changed_id_disabled = write_request(
            work,
            "req_changed_id_disabled.json",
            {
                "localEnabled": True,
                "access": "project",
                "approvedRoots": [str(media_dir)],
                "tunnelEnabled": False,
                "tunnelId": "tun_synthetic_02",
                "runtimeKey": "",
                "rotateToken": False,
            },
        )
        cleared_res = run_helper(
            [writer, "--apply-settings-file", str(req_changed_id_disabled)],
            env=env,
            stdin=lease,
        )
        if cleared_res.returncode != 0:
            raise RuntimeError(f"changing tunnelId with disabled tunnel failed: {cleared_res.stderr}")
        disk_cleared = json.loads(settings_path.read_text(encoding="utf-8"))
        if disk_cleared["runtimeKey"] != "":
            raise RuntimeError("previous runtimeKey was retained across a different tunnelId")

        # Save new synthetic key B and verify disabled local MCP returns exit 2 on --local-token.
        req_disabled_local = write_request(
            work,
            "req_disabled_local.json",
            {
                "localEnabled": False,
                "access": "inspect",
                "approvedRoots": [],
                "tunnelEnabled": False,
                "tunnelId": "tun_synthetic_02",
                "runtimeKey": SYNTHETIC_KEY_B,
                "rotateToken": False,
            },
        )
        if run_helper([writer, "--apply-settings-file", str(req_disabled_local)], env=env, stdin=lease).returncode != 0:
            raise RuntimeError("disabling local MCP failed")
        if run_helper([helper, "--local-token"], env=env).returncode != 2:
            raise RuntimeError("--local-token must exit 2 when localEnabled is false")

        req_reenable = write_request(
            work,
            "req_reenable.json",
            {
                "localEnabled": True,
                "access": "inspect",
                "approvedRoots": [],
                "tunnelEnabled": True,
                "tunnelId": "tun_synthetic_02",
                "runtimeKey": "",
                "rotateToken": False,
            },
        )
        if run_helper([writer, "--apply-settings-file", str(req_reenable)], env=env, stdin=lease).returncode != 0:
            raise RuntimeError("re-enabling local MCP with retained key B failed")
        token_3 = json.loads(settings_path.read_text(encoding="utf-8"))["localBearer"]

        # 5. Reject unsafe permissions, hardlinks, symlinks, and invalid JSON without leaking secrets.
        # 5a. Loose file mode 0644 -> exit 1.
        os.chmod(settings_path, 0o644)
        for flag in ("--load", "--local-token"):
            bad_perm = run_helper([helper, flag], env=env)
            if bad_perm.returncode != 1:
                raise RuntimeError(f"{flag} accepted 0644 mcp-settings.json (code {bad_perm.returncode})")
            assert_no_secrets(bad_perm.stdout + bad_perm.stderr, (token_3,))
        os.chmod(settings_path, 0o600)

        # 5b. Loose directory mode 0755 -> exit 1.
        os.chmod(support_dir, 0o755)
        bad_dir = run_helper([helper, "--load"], env=env)
        if bad_dir.returncode != 1:
            raise RuntimeError(f"--load accepted 0755 support_dir (code {bad_dir.returncode})")
        assert_no_secrets(bad_dir.stdout + bad_dir.stderr, (token_3,))
        os.chmod(support_dir, 0o700)

        # 5c. Hardlink -> rejected on both load and save.
        hardlink_path = work / "hardlinked-settings.json"
        os.link(settings_path, hardlink_path)
        try:
            for flag in ("--load", "--local-token"):
                bad_hl = run_helper([helper, flag], env=env)
                if bad_hl.returncode != 1:
                    raise RuntimeError(f"{flag} accepted hardlinked mcp-settings.json")
                assert_no_secrets(bad_hl.stdout + bad_hl.stderr, (token_3,))
            bad_hl_write = run_helper([writer, "--apply-settings-file", str(req_reenable)], env=env, stdin=lease)
            if bad_hl_write.returncode != 1:
                raise RuntimeError("save overwrote a hardlinked mcp-settings.json")
            assert_no_secrets(bad_hl_write.stdout + bad_hl_write.stderr, (token_3,))
        finally:
            hardlink_path.unlink(missing_ok=True)

        # 5d. Symlink mcp-settings.json -> rejected on both load and save without touching target.
        backup_bytes = settings_path.read_bytes()
        symlink_target = work / "outside-target.json"
        symlink_target.write_bytes(backup_bytes)
        os.chmod(symlink_target, 0o600)
        settings_path.unlink()
        os.symlink(symlink_target, settings_path)
        try:
            for flag in ("--load", "--local-token"):
                bad_sym = run_helper([helper, flag], env=env)
                if bad_sym.returncode != 1:
                    raise RuntimeError(f"{flag} accepted symlinked mcp-settings.json")
                assert_no_secrets(bad_sym.stdout + bad_sym.stderr, (token_3,))
            bad_sym_write = run_helper([writer, "--apply-settings-file", str(req_initial)], env=env, stdin=lease)
            if bad_sym_write.returncode != 1:
                raise RuntimeError("save followed or overwrote symlinked mcp-settings.json")
            if symlink_target.read_bytes() != backup_bytes:
                raise RuntimeError("symlink target was modified during rejected write")
        finally:
            settings_path.unlink(missing_ok=True)
            settings_path.write_bytes(backup_bytes)
            os.chmod(settings_path, 0o600)

        # 5e. Corrupt JSON -> exit 1 (not exit 2).
        settings_path.write_text("{corrupt json\n", encoding="utf-8")
        os.chmod(settings_path, 0o600)
        corrupt_load = run_helper([helper, "--load"], env=env)
        if corrupt_load.returncode != 1:
            raise RuntimeError(f"corrupt mcp-settings.json returned {corrupt_load.returncode}, expected 1")
        settings_path.write_bytes(backup_bytes)
        os.chmod(settings_path, 0o600)

        # 6. Copyable instructions across en/es/ja/it: exact relay path, Premiere, STDIO, zero secrets.
        expected_relay = os.path.join(os.path.dirname(os.path.realpath(helper)), "premiere-relay")
        if os.path.exists(expected_relay):
            expected_relay = os.path.realpath(expected_relay)
        for lang in ("en", "es", "ja", "it"):
            lang_env = dict(env, APERTURE_LANG=lang)
            ins = run_helper([helper, "--print-instructions"], env=lang_env)
            if ins.returncode != 0:
                raise RuntimeError(f"--print-instructions failed for {lang}: {ins.stderr}")
            out = ins.stdout
            assert_no_secrets(out, (token_1, token_2, token_3))
            command_lines = [line for line in out.splitlines() if line.startswith("Codex CLI: ")]
            if (len(command_lines) != 1
                    or shlex.split(command_lines[0].removeprefix("Codex CLI: ")) != [
                        "codex", "mcp", "add", "Premiere", "--", expected_relay
                    ] or expected_relay not in out.splitlines()):
                raise RuntimeError(f"invalid standalone path or quoted Codex command for {lang}")
            restart = {"en": "restart", "es": "reinicia", "ja": "再起動", "it": "riavvia"}[lang]
            for required in ("Premiere", "STDIO", "args", "env", "cwd", expected_relay,
                             "codex mcp add Premiere -- ", "OpenAI Secure MCP Tunnel",
                             "Tunnel ID", "Runtime API Key", "ApertureCut MCP Setup", restart):
                if required not in out:
                    raise RuntimeError(f"--print-instructions ({lang}) missing {required!r}")

        # The parent still owns the lock after all writer processes exited.
        try:
            fcntl.flock(unheld, fcntl.LOCK_EX | fcntl.LOCK_NB)
        except BlockingIOError:
            pass
        else:
            raise RuntimeError("the helper released the editor's exclusive lock")
    with lock_path.open("a") as next_editor:
        fcntl.flock(next_editor, fcntl.LOCK_EX | fcntl.LOCK_NB)

    # 7. Loopback /readyz probe check.
    class Ready(http.server.BaseHTTPRequestHandler):
        def do_GET(self):
            self.send_response(self.server.status if self.path == "/readyz" else 404)
            self.end_headers()

        def log_message(self, format, *args):
            return

    url = Path(home, "health.url")
    with http.server.HTTPServer(("127.0.0.1", 0), Ready) as server:
        url.write_text(f"http://127.0.0.1:{server.server_port}", encoding="utf-8")
        thread = threading.Thread(target=server.serve_forever, daemon=True)
        thread.start()
        try:
            for status in (200, 204, 302, 503):
                server.status = status
                result = run_helper([helper, "--check-ready", str(url)], env=env)
                if (result.returncode == 0) != (status == 200):
                    raise RuntimeError(f"incorrect readiness for HTTP {status}")
        finally:
            server.shutdown()
            thread.join()

# 8. Symlinked ApertureCut support directory must be rejected.
with tempfile.TemporaryDirectory() as home2, tempfile.TemporaryDirectory() as real_target:
    os.chmod(real_target, 0o700)
    app_sup = Path(home2, "Library/Application Support")
    app_sup.mkdir(parents=True, mode=0o700)
    os.chmod(Path(home2, "Library"), 0o700)
    os.chmod(app_sup, 0o700)
    os.symlink(real_target, app_sup / "ApertureCut")
    sym_dir_res = run_helper([helper, "--load"], env=dict(os.environ, HOME=home2))
    if sym_dir_res.returncode != 1:
        raise RuntimeError(f"symlinked ApertureCut dir returned {sym_dir_res.returncode}, expected 1")

# 9. Companion GUI launcher validation (--locate-editor).
staged_parent = Path(os.path.realpath(launcher)).parents[3]
staged_editor = staged_parent / "ApertureCut.app/Contents/MacOS/ApertureCut"
if not staged_editor.is_file():
    raise RuntimeError("missing staged sibling ApertureCut.app")
real_check = run_helper([launcher, "--locate-editor", str(staged_parent)], env=os.environ)
if real_check.returncode != 0 or real_check.stdout.strip() != os.path.realpath(staged_editor):
    raise RuntimeError("launcher did not resolve the staged sibling ApertureCut.app")

with tempfile.TemporaryDirectory() as fake_stage:
    stage_path = Path(fake_stage)
    missing_app = run_helper([launcher, "--locate-editor", str(stage_path)], env=os.environ)
    if missing_app.returncode == 0:
        raise RuntimeError("launcher succeeded when ApertureCut.app was missing")

    macos_dir = stage_path / "ApertureCut.app/Contents/MacOS"
    macos_dir.mkdir(parents=True, mode=0o755)
    fake_bin = macos_dir / "ApertureCut"
    fake_bin.write_text("#!/bin/sh\nexit 0\n", encoding="utf-8")
    os.chmod(fake_bin, 0o755)

    ok_locate = run_helper([launcher, "--locate-editor", str(stage_path)], env=os.environ)
    expected_bin = os.path.realpath(fake_bin)
    if ok_locate.returncode != 0 or ok_locate.stdout.strip() != expected_bin:
        raise RuntimeError(f"launcher locate mismatch: code={ok_locate.returncode}, out={ok_locate.stdout!r}")

    # Replace binary with a symlink -> launcher must reject it.
    outside_bin = stage_path / "outside-editor"
    outside_bin.write_text("#!/bin/sh\nexit 0\n", encoding="utf-8")
    os.chmod(outside_bin, 0o755)
    fake_bin.unlink()
    os.symlink(outside_bin, fake_bin)
    sym_locate = run_helper([launcher, "--locate-editor", str(stage_path)], env=os.environ)
    if sym_locate.returncode == 0:
        raise RuntimeError("launcher accepted symlinked ApertureCut executable")
