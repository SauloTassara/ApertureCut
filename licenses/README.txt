ApertureCut - third-party provenance (development preview)
2026-12-11

FilmCraft
  https://github.com/storytold/filmcraft/tree/649f2768dcfa3dfd41bbff4d8b8321d9b7393ab0
  The editor is built from this revision with the changes in
  patches/filmcraft-aperture.patch, including local control, guarded edits,
  import reporting, receipt integration and delivery checks for exports.
  FilmCraft's original NOTICE, MIT and Apache-2.0 texts, asset attribution,
  application icon licence and bundled font notices are in FilmCraft/.
  The setup launcher uses the FilmCraft icon, not the editing engine.

Palmier Pro - last-gpl-source
  https://github.com/palmier-io/palmier-pro/tree/8805801fa4df8bc2dbc57cb0a854a1f5108f95c6
  The editor's native/src/dialogue.rs is a modified Rust port of the
  historical Sources/PalmierPro/Transcription/WordCutPlanner.swift planning
  logic, including range merging. It adds frame validation; it is not
  Palmier's editor or a generative service. See Palmier-Pro/LICENSE for the
  upstream GPL version 3 text. No later proprietary Palmier release is used.

OpenAI tunnel-client - v0.0.22, darwin/arm64
  https://github.com/openai/tunnel-client/releases/tag/v0.0.22
  The editor bundles tunnel-client and its cloudflared companion from the
  checksum-pinned archive. The binaries are signed ad hoc for this preview.
  Their original LICENSE, NOTICE, licence report, SBOM and companion
  manifest are under OpenAI-Tunnel/. See also tunnel.lock.json in Resources.

This file records provenance, not a complete distribution clearance. Retain
the exact build sources, patches, dependency locks and build scripts. Before
sharing a binary, review the combined licensing and corresponding-source
requirements, including those of dependencies and any additional fonts.
