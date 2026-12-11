# First ARM64 CI run — 2026-12-11
Run: https://github.com/SauloTassara/ApertureCut/actions/runs/48801419803
Commit: adf1363f79424f3ebc89f849313eb1faef72cd5f
Actual job: 150040186467; Xcode 27.1 SDK 27.0, aarch64 Darwin, Rust 1.99.1.
Passed: Swift typecheck, plist, shell parse, native clippy, exact pinned FilmCraft checkout and patch application, tunnel archive download and SHA-256. Failed: native unit test policy::tests::imports_are_scoped_and_exports_no_overwrite at policy.rs:181 with "symbolic links are not permitted in project-scoped access" (macOS tempfile aliases under /var or /tmp). Ten of eleven unit tests passed; integration tests and editor compilation were not reached.
Local correction: canonicalize the trusted synthetic fixture root; canonicalize only locally approved folders during Swift setup, and add Unix regression coverage for links within approved roots. Do not allow arbitrary symlinks in agent input.
No automatic rerun. GitHub budget is zero for paid usage. Audit locally first. All further GitHub Actions dispatches, workflow reruns, remote publishing and real tunnel access are prohibited until explicit separate approval.

## Validation following the fix
- Windows: cargo test --locked --offline completed, 11 unit tests and 4 HTTP tests passed (15 total); cargo clippy --locked --offline --all-targets -- -D warnings passed. Reused existing local target cache.
- New Unix-only symlink regression test must still run on an actual Unix target.
- FilmCraft fork reproduced in the isolated workspace from the exact upstream pin plus the previously validated patch: local commit 6fd39bc.
- Confirmed engine.renderFrame dependencies (try_render_program_at, Tick::from_seconds_f64, Image::over_black_rgba8) exist in the pinned fork. This is source verification, not proof of linking.
- Agy Carbon High follow-up timed out. Neon Orchestrator headless was stopped by its own command permission gate; no audit verdict. Do not circumvent permissions. Neon XHigh independent read-only review was started.
- No GitHub Actions rerun and no remote changes.
