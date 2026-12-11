# ApertureCut CI handoff — 2026-12-11

Development snapshot, not a production release.

- Source: C:\Users\saulo\Documents\ApertureCut (uncommitted Astra changes preserved in separate snapshot).
- Base ApertureCut d09359a; FilmCraft integration e9dd3c0; upstream FilmCraft 649f2768dcfa3dfd41bbff4d8b8321d9b7393ab0.
- Regenerated integration patch from the actual working tree with a temporary Git index. Reversed patch against the staged snapshot and checked exact pinned upstream tree hash.
- Windows native tests: 15 passed; Clippy strict: passed.
- Includes Astra's actual bridge retry/long-job changes, persistent ledger, single-instance lock, and offscreen render changes; these require Mac integration tests.
- Cargo lock from Astra's actual fork included in patch. Editor build uses --locked.
- Original local repository and uncommitted Astra changes are preserved.
- Manual GitHub Actions workflow on the standard ARM64 xcode-27 runner. No secrets, personal media, local MCP credentials, runtime binaries or build cache in Git. No deployment/publishing.
- Artifact is development-only, ad-hoc signed, and retained for seven days.
- Mac GUI behavior, actual GPU/VideoToolbox performance, Keychain and tunnel interoperability, derived-output path safety, atomic native revision checks and production readiness remain unproven. Do not activate remote access with real credentials before review.
