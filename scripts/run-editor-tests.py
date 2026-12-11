"""Resolve Cargo artifacts from this build only. A zero-test run is not a pass."""
import json
from pathlib import Path
import re
import subprocess
import sys

# package: (required test names, libtest filters; an empty list selects the entire suite)
SUITES = {
    "filmcraft-automation": (
        [
            "aperture_partial_import_preserves_structured_error_over_mcp",
            "aperture_delivery_must_match_the_resolved_start_path",
            "lost_guarded_start_reply_signals_the_actual_worker",
            "export_progress_and_cancel",
            "lost_reply_does_not_replay_edit",
        ],
        [],
    ),
    "filmcraft-export": (
        [
            "existing_primary_and_secondary_files_are_not_truncated",
            "streaming_delivery_rejects_missing_and_replaced_destinations",
            "an_earlier_component_is_rechecked_when_the_set_is_complete",
            "guarded_movie_and_op_atom_check_delivery_in_the_real_exporter",
            "a_displaced_reservation_is_an_error_and_the_replacement_is_kept",
            "gif_output_goes_through_the_reserved_handle_and_a_displaced_path_is_an_error",
            "op_atom_writes_one_file_per_essence",
            "image_sequences_keep_alpha_when_asked",
            "mp4_faststart_preserves_video_and_audio_for_every_output",
            "a_10_bit_ramp_keeps_its_codes_in_10_bit_files",
            "only_encoders_above_8_bit_get_float_frames",
            "hdr_exports_signal_pq_and_hlg",
            "only_pq_has_static_metadata_and_it_is_what_h264_writes",
            "high10_export_encodes_sdr_and_hdr_frames_at_10_bits",
        ],
        [
            "exclusive_output_tests",
            "a_displaced_reservation_is_an_error",
            "gif_output_goes_through_the_reserved_handle",
            "op_atom_writes_one_file_per_essence",
            "image_sequences_keep_alpha_when_asked",
            "mp4_faststart_preserves_video_and_audio_for_every_output",
            "ten_bit_tests::",
            "hdr_tests::",
            "hdr_exports_signal_pq_and_hlg",
        ],
    ),
    "filmcraft-engine": (
        [
            "aperture_guarded_exports_preserve_existing_actual_outputs",
            "aperture_guarded_export_worker_start_failure_leaves_no_phantom_job",
            "aperture_explicit_import_never_expands_a_numbered_sequence",
            "lost_start_reply_cancels_only_owned_job_and_waits_for_terminal",
            "ranges_resolve_and_sidecar_captions_are_written",
            "caption_sidecars_keep_only_the_exported_interval",
            "queue_cancels_a_running_export_and_retries_a_failed_one",
            "project_search_finds_unused_sources_unicode_context_and_exact_ranges",
            "opening_hit_seeks_the_source_without_marks_or_document_changes",
            "timecodes_and_speakers_follow_the_options",
            "hdr_lumetri_and_mastering_metadata_through_commands",
        ],
        [
            "aperture_guarded_export",
            "aperture_explicit_import",
            "lost_start_reply_cancels_only_owned_job",
            "ranges_resolve_and_sidecar_captions_are_written",
            "caption_sidecars_keep_only_the_exported_interval",
            "queue_cancels_a_running_export_and_retries_a_failed_one",
            "transcript_search::",
            "transcript_export::",
            "hdr_lumetri_and_mastering_metadata_through_commands",
        ],
    ),
    "filmcraft-ui-egui": (
        [
            "aperture_atomic_guard_reports_partial_import_and_obeys_stop_policy",
            "aperture_atomic_guard_keeps_optional_warnings_distinct_from_failed_inputs",
            "aperture_atomic_guard_rejects_an_intervening_edit",
            "aperture_atomic_guard_checks_ui_before_input_admission",
            "catalogs_are_well_formed",
            "japanese_needs_an_installed_font",
            "every_latin_and_cyrillic_catalog_renders_with_the_bundled_fonts",
            "cached_results_survive_playhead_and_refresh_after_undo_and_replacement",
            "the_web_path_searches_in_steps_and_a_newer_query_replaces_an_unfinished_one",
            "a_typed_extension_picks_the_format_and_any_other_name_gets_the_chosen_one",
        ],
        [
            "aperture_atomic_guard",
            "i18n::",
            "cached_results_survive_playhead_and_refresh_after_undo_and_replacement",
            "the_web_path_searches_in_steps_and_a_newer_query_replaces_an_unfinished_one",
            "a_typed_extension_picks_the_format_and_any_other_name_gets_the_chosen_one",
        ],
    ),
    "filmcraft": (
        [
            "a_refusal_never_blocks_on_a_modal_before_the_event_loop_on_macos",
        ],
        [
            "a_refusal_never_blocks_on_a_modal_before_the_event_loop_on_macos",
        ],
    ),
}


def run_suite(name, binary, directory):
    required, filters = SUITES[name]
    report = subprocess.run(
        [binary, *filters, "--color", "never", "--format", "pretty", "--test-threads=1"],
        cwd=directory, stdout=subprocess.PIPE, stderr=subprocess.STDOUT,
        text=True, encoding="utf-8", errors="replace",
    )
    print(report.stdout, flush=True)
    report.check_returncode()
    if not re.search(r"^test result: ok\. [1-9][0-9]* passed;", report.stdout, re.MULTILINE):
        raise ValueError(f"No passing tests for {name}")
    for case in required:
        if not re.search(rf"^test (?:\w+::)*{re.escape(case)} \.\.\. ok$", report.stdout, re.MULTILINE):
            raise ValueError(f"Missing passing regression: {name}/{case}")


def main(path):
    found = {}
    with open(path, encoding="utf-8") as stream:
        for line in stream:
            entry = json.loads(line)
            if entry["reason"] != "compiler-artifact" or not entry["profile"]["test"] or not entry.get("executable"):
                continue
            name = entry["target"]["name"].replace("_", "-")
            if name in SUITES:
                if name in found:
                    raise ValueError(f"Ambiguous test target: {name}")
                found[name] = (entry["executable"], Path(entry["manifest_path"]).parent)
    if set(found) != set(SUITES):
        raise ValueError(f"Missing test artifacts: {sorted(set(SUITES) - set(found))}")
    for name in SUITES:
        print(f"Running {name} regressions", flush=True)
        run_suite(name, *found[name])


if __name__ == "__main__":
    main(sys.argv[1])
