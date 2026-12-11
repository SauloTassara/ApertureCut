# ApertureCut — personal Apple Silicon editor

Development preview (0.1.0). The FilmCraft Rust editor is the only authoritative project, timeline, renderer and undo engine. Palmier's historical open-source word-cut planner has been ported to Rust. The other Palmier features are candidates for individual ports; no second editor is embedded.

## What's in this checkout
- Exact upstream commits in `upstreams.lock.json`; integrated FilmCraft tree hash pinned in `patches/filmcraft-tree.txt`.
- FilmCraft integration in `patches/filmcraft-aperture.patch` (preserving Spanish, Japanese, and Italian UI catalogs).
- `native/`: one authenticated loopback RMCP gateway (`127.0.0.1:19790`), `Premiere` tool discovery, durable `operations.jsonl` receipt journal, scoped media search, dialogue-cut planning, and the local STDIO `premiere-relay` binary.
- `macos/`: Keychain-free native AppKit setup helper (`ApertureConfig.swift`) and companion GUI launcher (`ApertureSetupLauncher.swift` / `ApertureCut MCP Setup.app`), localized for `en`, `es`, `ja`, and `it`, with copyable connection instructions, ChatGPT desktop app detection, and optional OpenAI tunnel supervision.
- `runtime/`: optional local cache of the official `arm64` OpenAI tunnel client archive (`v0.0.22`). The Mac build downloads it when missing and verifies its pinned SHA-256.

## Build on your own Mac
Requires Apple Silicon (`arm64`), macOS 27, Xcode with the matching SDK, Python 3, Git, and stable Rust (`1.99.1` pinned in CI; at least `1.95`). A Windows checkout cannot compile the Apple `AppKit` / `Security` portions or sign `.app` bundles.

Transfer this project including `licenses`, `native`, `macos`, `scripts`, `patches`, and both lock manifests (`upstreams.lock.json`, `tunnel.lock.json`). You do not need to transfer `upstreams/` or Rust `target/`/`build/` caches; `scripts/build-macos.sh` fetches the pinned FilmCraft commit (`649f2768dcfa3dfd41bbff4d8b8321d9b7393ab0`) when absent and verifies the exact integrated tree (`patches/filmcraft-tree.txt`) with `--locked` builds.

Run:

    bash scripts/build-macos.sh

It builds a local archive `dist/ApertureCut-arm64.app.zip` containing a single `ApertureCut/` folder with both `ApertureCut.app` and `ApertureCut MCP Setup.app`. No `sudo`, no background daemon, no login item, and no automatic launch. Private builds use ad-hoc code signing (`codesign --sign -`); no notarization or publication is performed.

## Initial setup and connection
1. **First launch:** Open `ApertureCut.app`. When `~/Library/Application Support/ApertureCut/mcp-settings.json` does not exist yet (fresh install; no Keychain dependency or migration), the native **Premiere MCP Setup** dialog opens automatically:
   - Enable or leave disabled local Premiere MCP (`127.0.0.1:19790`).
   - Choose an explicit access mode:
     - **Inspect only** (read-only).
     - **Project operations** (restricted command allowlist and approved media folders; not an OS kernel sandbox).
     - **Full editor access** (opt-in; requires explicit warning confirmation before saving).
   - Add one or more approved media folders.
   - Optionally enable **OpenAI Secure MCP Tunnel** with your workspace **Tunnel ID** and **Runtime API Key** (also requires explicit confirmation).
   - Click **Save**. If configuration fails validation or you cancel, readable recovery options are shown and **MCP does not start**.
2. **Copyable connection instructions:** Saving settings (or clicking **Connection instructions…**) displays copyable instructions without exposing tokens or API keys:
   - **Server name:** `Premiere`
   - **Transport:** `STDIO`
   - **Command:** exact resolved absolute path to `premiere-relay` (for `/Applications`: `/Applications/ApertureCut.app/Contents/MacOS/premiere-relay`)
   - **Arguments (`args`), Environment (`env`), Working directory (`cwd`):** all empty
   - **Codex CLI registration example:**
         codex mcp add Premiere -- /Applications/ApertureCut.app/Contents/MacOS/premiere-relay
   - **Operating order:** Always **open `ApertureCut.app` first** (the relay never starts a headless editor), then connect your client and **refresh tools**. After a token rotation (including scope changes), restart the `Premiere` connection so it starts a **new `premiere-relay` process** before refreshing tools. Re-listing tools on the previous process does not update its token.
3. **Graphical reconfiguration without Terminal:** Quit `ApertureCut.app` first, then open **`ApertureCut MCP Setup.app`** (distributed next to `ApertureCut.app`; keep both apps together, e.g. in `/Applications`). It reuses `ApertureCut --configure-mcp` under the exclusive `editor.lock` lease and warns you if the editor is still open. You can also run from Terminal when the editor is closed:

       open -na /Applications/ApertureCut.app --args --configure-mcp

4. **Plain-text `0600` settings storage & remote tunnel notes:**
   - Settings are stored in `~/Library/Application Support/ApertureCut/mcp-settings.json` with `0600` file permissions inside a `0700` private directory, validated as a regular user-owned file (symlinks and hardlinks are rejected) and updated atomically via a private temporary file + `rename` while holding the editor lease (`SecRandomCopyBytes` generates the 64-hex local bearer token).
   - A saved `Runtime API Key` is retained when left blank **only** if the `Tunnel ID` is non-empty and unchanged; changing or clearing `Tunnel ID` clears the stored key. Never paste tokens or keys into scripts, CLI arguments, project files, or logs.
   - Remote connection uses **OpenAI Secure MCP Tunnel**. Saving settings or detecting the ChatGPT desktop app does **not** auto-register connectors in ChatGPT and does **not** pre-validate live tunnel readiness; select your custom connector manually in ChatGPT.

   - The complete UTF-8 settings document, including its trailing newline, must fit in 65,536 bytes. A failed size check leaves the previous file intact. Reconnect a missing drive or explicitly remove/reselect an unavailable approved folder before enabling MCP. Setup-only exit codes: `0` saved, `3` cancelled, `4` editor busy (dialog shown), `1` failure. The test-only settings writer is not part of either app.

## Recovery and validation

- Guarded disk exports verify file identity and length at delivery, including sequence frames, OP-Atom channels and any written caption sidecar. A failed operation may have left useful partial files. Inspect them before retrying; a later user move does not invalidate a previously delivered receipt.
- For a partial guarded import, the MCP result sets `isError` and returns JSON with `partial`, `items`, `importedInputs`, and `failedInputs` (zero-based index and path). A batch marks that step failed, includes its result, and stops unless `stop_on_error: false` was explicit. Already imported clips remain. Optional ingest/transcription warnings alone do not fail a successful import. Inspect `premiere_receipt` and a fresh snapshot before retrying **only** missing inputs with a new operation ID.
- Operation identities persist in `~/Library/Application Support/ApertureCut/operations.jsonl`; cached result bodies are bounded. Do not replay the full mutation after an uncertain outcome. The GUI-thread revision guard still applies.
- Windows regression runs are local evidence, not an Apple Silicon release. The manual `ApertureCut ARM64 validation` workflow checks named regressions, Unix-only output and path fixtures, and localization. Its native setup tests use a separate temporary writer built with `APERTURE_CONFIG_TESTS`.
- **Pending real Apple Silicon macOS 27 verification:**
  - Actual `swiftc` compilation of `macos/ApertureConfig.swift` and `macos/ApertureSetupLauncher.swift`, `plutil -lint`, `aarch64-apple-darwin` release packaging and ad-hoc `codesign`, execution of `scripts/test-config-helper.py` against the compiled macOS binaries, live GUI bridge E2E with Codex, Media Engine hardware acceleration, native speech, and live OpenAI tunnel connectivity require a real Apple Silicon Mac.

## Validation and third-party materials
- Use a clean checkout of the candidate commit, including `licenses/`. The workflow is manual only. A successful validation checks both macOS bundles, verifies required ZIP entries against staged files, then runs the pinned editor regressions before uploading the development artifact.
- The editor includes `Contents/Resources/Licenses/README.txt`, FilmCraft notices, the historical Palmier GPLv3 text and the pinned tunnel client's licence report, SBOM and companion manifest. The companion launcher also includes the FilmCraft icon notices.
- This is a development build, **not** a claim of distribution readiness. Review obligations for the modified planner and the combined application, including complete corresponding source, dependencies and additional fonts, before sharing. Ad-hoc signing is not Developer ID signing or notarization.
