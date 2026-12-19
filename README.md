# ApertureCut — personal Apple Silicon editor

[macOS 26 / 26.5.1 ローカルビルド手順](docs/MACOS26-JA.md)

Optimized release candidate (0.1.0), Apple Silicon only. The FilmCraft Rust editor is the only authoritative project, timeline, renderer and undo engine. Palmier's historical open-source word-cut planner has been ported to Rust. The other Palmier features are candidates for individual ports; no second editor is embedded.

## What's in this checkout
- Exact upstream commits in `upstreams.lock.json`; integrated FilmCraft tree hash pinned in `patches/filmcraft-tree.txt`.
- FilmCraft integration in `patches/filmcraft-aperture.patch` (preserving Spanish, Japanese, and Italian UI catalogs).
- `native/`: one authenticated loopback RMCP gateway (`127.0.0.1:19790`), `Premiere` tool discovery, durable `operations.jsonl` receipt journal, scoped media search, dialogue-cut planning, and the local STDIO `premiere-relay` binary.
- `macos/`: Keychain-free native AppKit setup helper (`ApertureConfig.swift`) and companion GUI launcher (`ApertureSetupLauncher.swift` / `ApertureCut MCP Setup.app`), localized for `en`, `es`, `ja`, and `it`, with separate copy buttons for the relay path and full instructions, and optional OpenAI tunnel supervision.
- `runtime/`: optional local cache of the official `arm64` OpenAI tunnel client archive (`v0.0.22`). The Mac build downloads it when missing and verifies its pinned SHA-256.

## What changed in the private candidate

- **Transcript search.** Search the project's transcribed source clips, even unused ones. In the editor use the Text panel search; for a scoped command use `transcript.search` with `{"scope":"project","query":"example"}`. No cloud account is needed. Local speech-to-text is available through the editor; the speech model is not part of the ZIP and requires a separate opt-in download. The search and transcript export panels include Japanese, Spanish and Italian labels.
- **Visual matches (MCP).** Call `premiere_visual_search` on an open sequence, for example `{"reference_seconds":1,"sample_seconds":[2,3,4],"limit":2}` for a sequence longer than 4 s. It compares colour and composition on a local 8×8 grid of 160-pixel thumbnails, returns ranked times and scores and does not change the playhead. Choose up to 24 distinct times in the same sequence. This is neither natural-language image search nor identity recognition. A change to the editing context or a 30 s deadline invalidates the comparison; resample a smaller set after checking the editor.
- **Colour.** The 10-bit SDR path preserves precision for supported encoders such as ProRes, DNxHR HQX and APV; selecting an 8-bit encoder still yields 8-bit video. The regression suite covers the inherited Rec.2100 PQ/HLG export pipeline with ProRes and software AVC, including BT.2020 and PQ mastering metadata. This does not certify a monitor, calibration or a hardware encoder. The private build does not use the upstream self-updater, a generative service, a remote speech provider or a commercial plugin bundle.
- **Two distinct clients.** For Codex on this Mac, keep the tunnel off and use the local relay below. For ChatGPT, the client and its managed companion are packaged with the app, but the account-side tunnel, permissions and custom connector must exist separately. Read limited non-secret startup diagnostics at `~/Library/Application Support/ApertureCut/editor/Logs/tunnel-status.txt`. A previous status is not a live connectivity test: check its timestamp, start the editor and refresh tools.

## Instalación rápida · 日本語

**ES:** Descomprime el ZIP y mueve juntas las dos apps a Aplicaciones. Abre ApertureCut y, solo si quieres IA, elige **Codex en esta Mac** o **Codex + ChatGPT**, conserva Proyecto, elige la carpeta de tus medios y guarda. Para Codex usa la ruta exacta que ves al guardar. Para volver a configurar, cierra el editor y abre ApertureCut MCP Setup. La firma es ad hoc; si macOS lo bloquea, verifica el origen y el SHA-256 y sigue la guía de seguridad de Apple. No desactives las protecciones del sistema.

**日本語:** ZIP を展開し、2 つのアプリを一緒に「アプリケーション」に移動します。ApertureCut を起動し、AI 連携が必要な場合のみ「この Mac の Codex」または「Codex + ChatGPT」を選びます。「プロジェクト操作」を選択したまま、素材フォルダを指定して保存してください。Codex には保存時に表示されるパスを使います。同じ Mac での利用にトンネルは不要です。設定を変更するには、エディタを終了して ApertureCut MCP Setup を開きます。アプリはアドホック署名で、公証はされていません。

## Build on your own Mac
Requires Apple Silicon (`arm64`), macOS 26.0 or later, macOS SDK 26 or newer (including 26.5), Apple Command Line Tools with Swift and Clang or full Xcode, Python 3.9+, Git, and stable Rust (`1.99.1` pinned in CI; at least `1.95`). A Windows checkout cannot compile the Apple `AppKit` / `Security` portions or sign `.app` bundles.

Transfer this project including `licenses`, `native`, `macos`, `scripts`, `patches`, and both lock manifests (`upstreams.lock.json`, `tunnel.lock.json`). You do not need to transfer `upstreams/` or Rust `target/`/`build/` caches; `scripts/build-macos.sh` fetches the pinned FilmCraft commit (`a6a4bf038ed7edd16008a8452502921fd211cfc6`) when absent and verifies the exact integrated tree (`patches/filmcraft-tree.txt`) with `--locked` builds.

Before building, use `bash scripts/build-macos.sh --swift-preflight` on an Apple Silicon Mac with the selected macOS SDK. It checks the property lists, type-checks the shipping helper, test writer and launcher with the package flags, then builds and exercises the file-lock bridge in isolation. It does not fetch, package or start the editor.

On Linux, `python3 scripts/check-swift-lease.py` with a C compiler and Swift 6 checks the lock protocol and parses the Apple sources offline. It cannot type-check AppKit, Security or Darwin. Only an Apple SDK run can clear that gate.

For the full build:

    bash scripts/build-macos.sh

It builds a local archive `dist/ApertureCut-arm64.app.zip` containing a single `ApertureCut/` folder with both `ApertureCut.app` and `ApertureCut MCP Setup.app`. No `sudo`, no background daemon, no login item, and no automatic launch. Private builds use ad-hoc code signing (`codesign --sign -`); no notarization or publication is performed.

## Initial setup and connection
1. **First launch:** Open `ApertureCut.app`. When `~/Library/Application Support/ApertureCut/mcp-settings.json` does not exist yet (fresh install; no Keychain dependency or migration), the native **Premiere MCP Setup** dialog opens automatically:
   - Choose **Editor only** (default, no MCP), **Codex on this Mac** (local Premiere MCP on `127.0.0.1:19790`), or **Codex + ChatGPT** (local MCP with a tunnel).
   - Choose an explicit access mode:
     - **Inspect only** (read-only).
     - **Project operations** (initial selection; restricted commands and approved media folders, not an OS kernel sandbox).
     - **Full editor access** (opt-in; requires explicit warning confirmation before saving).
   - For file operations, choose one or more specific media folders. Without them, scoped imports and exports remain unavailable.
   - Only for **Codex + ChatGPT**, configure **OpenAI Secure MCP Tunnel** with your workspace **Tunnel ID** and **Runtime API Key** (also requires explicit confirmation).
   - Click **Save**. If configuration fails validation or you cancel, readable recovery options are shown and **MCP does not start**.
2. **Copyable connection instructions:** Saving with MCP enabled (or clicking **Connection instructions…**) displays instructions with **Copy relay path** and **Copy instructions** without exposing tokens or API keys:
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
- Windows regression runs are local evidence, not an Apple Silicon release. The manual `ApertureCut ARM64 validation` workflow checks named regressions, Unix-only output and path fixtures, and localization. It re-extracts the ZIP into a path with spaces, verifies the two signatures there and runs the helper, launcher, relay and runtime checks from that copy. Its native setup tests use a separate temporary writer built with `APERTURE_CONFIG_TESTS`.
- **Pending real Apple Silicon macOS 26.0 and 26.5.1 verification:**
  - Actual `swiftc` compilation of `macos/ApertureConfig.swift` and `macos/ApertureSetupLauncher.swift`, `plutil -lint`, `aarch64-apple-darwin` release packaging and ad-hoc `codesign`, execution of `scripts/test-config-helper.py` against the compiled macOS binaries, live GUI bridge E2E with Codex, Media Engine hardware acceleration, native speech, and live OpenAI tunnel connectivity require a real Apple Silicon Mac.

## Validation and third-party materials
- Use a clean checkout of the candidate commit, including `licenses/`. The workflow is manual only. A successful validation checks both macOS bundles, verifies required ZIP entries against staged files, then runs the pinned editor regressions before uploading the `ApertureCut-arm64-release` artifact. Production executables use Swift `-O` and Cargo `--release` with opt-level 3, stripped debug information and no whole-workspace LTO. The workflow also checks offline relay initialization and tunnel supervision with synthetic configuration, not an actual remote session.
- Verify the downloaded inner ZIP against `SHA256SUMS.txt`. With the matching source checkout and Python 3, run `python3 scripts/verify-macos-archive.py --standalone dist/ApertureCut-arm64.app.zip`. This checks required entries, target architecture, bundled locks and runtime code hashes after ad-hoc signing; it does **not** replace verifying Apple signatures on a Mac.
- The editor includes `Contents/Resources/Licenses/README.txt`, FilmCraft notices, the historical Palmier GPLv3 text and the pinned tunnel client's licence report, SBOM and companion manifest. The companion launcher also includes the FilmCraft icon notices.
- This is a private optimized build, **not** a claim of distribution readiness. Review obligations for the modified planner and the combined application, including complete corresponding source, dependencies and additional fonts, before sharing. Ad-hoc signing is not Developer ID signing or notarization.
