# ApertureCut — personal Apple Silicon editor

Development preview (0.1.0). The FilmCraft Rust editor is the only authoritative project, timeline, renderer and undo engine. Palmier's historical open-source word-cut planner has been ported to Rust. The other Palmier features are candidates for individual ports; no second editor is embedded.

## What's in this checkout
- Exact upstream commits in upstreams.lock.json; both upstream checkouts are local.
- FilmCraft integration in patches/filmcraft-aperture.patch.
- native/: one authenticated RMCP gateway, Premiere tool discovery, operation receipts, scoped media search and dialogue-cut planning; local STDIO relay to that gateway.
- macos/: native settings helper with Keychain, ChatGPT desktop detection, optional tunnel supervision.
- runtime/: checksum-verified official arm64 OpenAI tunnel archive.

## Build on your own Mac
Requires Apple Silicon, macOS 27, Xcode with the matching SDK, Git and current stable Rust (at least 1.95). The Windows checkout cannot compile the Apple framework portions.
Transfer this project including native, macos, scripts, patches and runtime. You do not need to transfer the upstream checkouts or Rust target/build caches; the script can fetch the pinned FilmCraft commit.
Run:
    bash scripts/build-macos.sh
It builds a local .app archive only. No sudo, no daemon, no login item, no automatic launch. The first integration build can update FilmCraft's lockfile. The private build uses ad-hoc signing; no notarization or distribution is performed.

## Connect
Open the app once and choose the settings in the native configuration dialog. MCP starts only with explicit permission. Full editor access is opt-in, project mode provides a restricted command policy but is not a complete OS sandbox. The app owns one FilmCraft UI session; the local relay cannot open a headless session.
For Codex, once the app is in /Applications:
    codex mcp add Premiere -- /Applications/ApertureCut.app/Contents/MacOS/premiere-relay
For changes to settings, quit the editor, then:
    open -na /Applications/ApertureCut.app --args --configure-mcp
The official OpenAI custom MCP tunnel needs the personal workspace's configured tunnel ID and a runtime key with the appropriate tunnel permissions. Select the custom connector in ChatGPT once using the supported settings. Detection of the ChatGPT macOS app does not imply access to its authentication or automatic connector registration. Credentials live in Keychain. Do not paste tokens into scripts, project files, or logs.

## Verified status
On Windows, cargo test for native passed 14 tests: dialogue planner, scopes, session revisions, duplicate operation prevention, uncertain outcomes, HTTP auth/origin/host and mocked tool discovery. This is not a macOS end-to-end test. Actual Apple compilation, live GUI bridge, Media Engine performance, native speech, tunnel registration/termination and local Codex E2E still need testing on the Mac.
The current receipt ledger is session-local. Mutation preflight is serialized among gateway clients but not atomic with simultaneous manual UI edits. Large-file transfer, new Apple Speech/MLX providers and comprehensive semantic indexing are not yet integrated. Do not treat an uncertain result as an invitation to retry.
