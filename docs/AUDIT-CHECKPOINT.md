# Audit checkpoint: exclusive export and durable receipts

Status: DEVELOPMENT CANDIDATE. NOT RELEASE READY. No additional GitHub Actions run.

## Evidence
- Root baseline 6b01136; fork baseline 6fd39bc; upstream pinned in upstreams.lock.json.
- Earlier local validation: 18/18 native tests and strict Clippy passed. Real FilmCraft automation/export test targets passed cargo check --locked --offline --tests (12m57s).
- Independent Claude Opus 5.5 High review of preceding diff returned conditional FAIL: possible writer bypass, ambiguous captionSidecar, terminal success ambiguity and missing regression tests. Confirmed journal tail recovery and receipt lookup ordering.
- Current native validation: 16 unit + 5 HTTP = 21 tests passed on Windows; strict Clippy passed. A Windows fixture originally tried to open a locked journal; fixed test to inspect the file after releasing the lock. Mac-only symlink regression remains unexecuted.
- Actual backend regression suite job 33fd5639-5503-4f62-b57b-72869082ed8f: latest source check and real export tests requested, not yet confirmed.
- ARM64 cargo metadata: 727 resolved packages/nodes, locked graph with rmcp 3.6.0; this is dependency resolution, not Apple compilation.
- Tunnel client v0.0.22 actual CLI flags verified. Real Keychain and tunnel remain untested.
- Integration patch regenerated via isolated temporary Git index and checked by exact forward/reverse tree equality against pinned FilmCraft.

## Implemented
- Durable reservations and terminal records; detect a torn final record, fail closed on complete corrupt records, mark pending as unknown after reopen, refuse new reservations after storage error.
- Original-request fingerprint and receipt lookup before filesystem checks; binds access and roots, version 2 fingerprint. Legacy fingerprints fail closed.
- Explicit output policy in native writer, exclusive creation of main output, image frames, OP-Atom files and caption sidecars. Guarded writes refuse external sink/pre-opened handle. Sidecar extension is derived from the actual file name, not dots in the parent directory.
- Job result now exposes success derived from the engine Result. Waited engine export and MCP progress path require explicit terminal success and a report. On cancellation preserve partial output instead of deleting files by name/date. No automatic cleanup of uncertain ownership.
- Restricted project-scope exports must use separate command_run, not command_batch, to preserve terminal tracking. Full trust mode remains explicit. Additional real backend regression tests for derived file collisions, PNG sequences and caption sidecars.

## Remaining release gates
- Verify new real backend tests (engine, writer, long-job); apply corrections for any failure.
- Alternate BridgeClient.execute waited-export path must also require positive terminal report (existing fixture schema must be updated).
- Atomic GUI-thread compare-and-execute guard for project mutations; preflight remains best effort.
- Filesystem ancestor replacement races, multi-file export partial completion, remaining scoped command/path review; no claim of OS sandbox.
- Lifecycle and Keychain changes, local relay integration, actual tunnel, complete ARM64 app linking/package/GUI validation.
- Reaudit actual revised diff; no PASS by inference from a timeout. No GitHub dispatch until explicit approval and readiness.
