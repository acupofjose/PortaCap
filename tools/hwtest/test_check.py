"""Tests for check.py, using made-up logs. Run: python3 -m unittest discover tools/hwtest"""

import os
import tempfile
import unittest
from datetime import datetime, timedelta, timezone

import check

START = datetime(2026, 11, 22, 12, 0, 0, tzinfo=timezone.utc)


def line(seconds, event, **fields):
    """One log line `seconds` after the start, written the way the app writes it."""
    stamp = (START + timedelta(seconds=seconds)).strftime("%Y-%m-%dT%H:%M:%S.%fZ")
    parts = []
    for key, value in fields.items():
        parts.append(f'{key}={value}' if isinstance(value, (int, float)) and not isinstance(value, bool) else f'{key}="{value}"' if isinstance(value, str) else f"{key}={str(value).lower()}")
    return f'{stamp}  INFO hwtest event="{event}" ' + " ".join(parts)


def started(seconds, mode="1920×1080 · 60.00 fps · 420v", speed="Super", audio=True):
    return line(seconds, "capture_started", device="USB3 Video", mode=mode, fps=60.0,
                outcome="Exact", usb_speed=speed, audio_running=audio, audio_problem="None")


def stats(seconds, arrival=60.0, buffer=30.0, underruns=0, skipped=0, lost=None):
    extra = {} if lost is None else {"lost_pictures": lost}
    return line(seconds, "stats", arrival_fps=f"{arrival}", content_fps=f"{arrival}", jitter_ms="2.0",
                latency_p95_ms="8.0", skipped=skipped, **extra, audio_running=True,
                audio_buffer_ms=f"{buffer}", audio_underruns=underruns, av_offset_ms=0)


def run(step, lines):
    events = check.parse_log("\n".join(lines))
    results = check.STEPS[step][2](events)
    return {name: ok for name, ok, _ in results}


class ParsingTests(unittest.TestCase):
    def test_reads_quoted_numbers_and_optional_values(self):
        events = check.parse_log('2026-11-22T12:00:00.500000Z  INFO hwtest event="capture_started" device="USB3 Video" fps=60.0 audio_input=Some("USB2 Digital Audio") names=["a", "b"]')
        self.assertEqual(events[0]["device"], "USB3 Video")
        self.assertEqual(events[0]["audio_input"], "USB2 Digital Audio")
        self.assertEqual(check.number(events[0], "fps"), 60.0)

    def test_unwraps_optional_values_that_are_not_text(self):
        events = check.parse_log('2026-11-22T12:00:00.5Z  INFO hwtest event="capture_started" usb_speed=Some(High) audio_problem=None')
        self.assertEqual(events[0]["usb_speed"], "High")
        self.assertEqual(events[0]["audio_problem"], "None")

    def test_reads_logs_in_the_encodings_windows_produces(self):
        text = line(0, "capture_started", mode="1920×1080 · 60.00 fps") + "\r\n"
        for encoding in ("utf-8", "utf-8-sig", "utf-16"):
            with self.subTest(encoding=encoding), tempfile.TemporaryDirectory() as folder:
                path = os.path.join(folder, "run.log")
                with open(path, "wb") as log:
                    log.write(text.encode(encoding))
                events = check.parse_log(check.read_log(path))
                self.assertEqual(events[0]["mode"], "1920×1080 · 60.00 fps")

    def test_ignores_other_log_lines_and_colour_codes(self):
        text = "random line\n\x1b[2m2026-11-22T12:00:00.5Z\x1b[0m INFO other event=\"x\""
        self.assertEqual(check.parse_log(text), [])


class StepTests(unittest.TestCase):
    def test_baseline_passes_on_a_healthy_run(self):
        lines = [started(0), line(0.3, "signal", presence="live")] + [stats(2 * i) for i in range(1, 6)]
        self.assertTrue(all(run("baseline", lines).values()))

    def test_baseline_fails_on_low_fps_and_underruns(self):
        lines = [started(0), line(0.3, "signal", presence="live")] + [stats(2 * i, arrival=41.0, underruns=9) for i in range(1, 6)]
        result = run("baseline", lines)
        self.assertFalse(result["arrival fps within 5% of the mode"])
        self.assertFalse(result["audio underruns <= 2"])

    def test_baseline_judges_lost_pictures_not_dropped_copies(self):
        head = [started(0), line(0.3, "signal", presence="live")]
        copies_only = head + [stats(2 * i, skipped=80 * i, lost=2) for i in range(1, 6)]
        self.assertTrue(run("baseline", copies_only)["lost pictures <= 30"])
        real_losses = head + [stats(2 * i, skipped=80 * i, lost=20 * i) for i in range(1, 6)]
        self.assertFalse(run("baseline", real_losses)["lost pictures <= 30"])

    def test_full_screen_switches_do_not_count(self):
        lines = [started(0), line(0.3, "signal", presence="live"), stats(2, lost=0),
                 line(3, "fullscreen", state="enter"), stats(4, lost=20), stats(6, lost=34), stats(8, lost=35)]
        self.assertTrue(run("baseline", lines)["lost pictures <= 30"])

    def test_old_logs_without_lost_pictures_fall_back_to_skipped(self):
        lines = [started(0), line(0.3, "signal", presence="live")] + [stats(2 * i, skipped=50) for i in range(1, 6)]
        self.assertFalse(run("baseline", lines)["lost pictures <= 30"])

    def test_hotplug_needs_the_whole_sequence(self):
        good = [line(0, "devices", count=1, names="[]"), started(0.1), line(10, "devices", count=0, names="[]"),
                line(10.1, "device_lost"), line(20, "devices", count=1, names="[]"), started(20.2)] + [stats(22 + 2 * i) for i in range(3)]
        self.assertTrue(all(run("hotplug", good).values()))
        no_restart = good[:5] + [line(30, "signal", presence="live")]
        self.assertFalse(run("hotplug", no_restart)["capture restarted by itself after replug"])

    def test_signal_sequence(self):
        lines = [line(1, "signal", presence="live"), line(9, "signal", presence="no_frames"), line(20, "signal", presence="live")]
        self.assertTrue(all(run("signal", lines).values()))
        self.assertFalse(all(run("signal", lines[:2]).values()))

    def test_fullscreen_pointer_hide_timing(self):
        lines = [line(1, "fullscreen", state="enter"), line(3.1, "pointer", state="hidden"),
                 line(8, "pointer", state="shown"), line(9, "fullscreen", state="leave")]
        self.assertTrue(all(run("fullscreen", lines).values()))
        # The mouse may have been still before full screen began, so a quick first hide is fine.
        quick = [lines[0], line(1.8, "pointer", state="hidden")] + lines[2:]
        self.assertTrue(all(run("fullscreen", quick).values()))
        too_slow = [lines[0], line(12, "pointer", state="hidden"), line(13, "pointer", state="shown"),
                    line(14, "fullscreen", state="leave")]
        self.assertFalse(all(run("fullscreen", too_slow).values()))

    def test_drift_detects_a_creeping_audio_buffer(self):
        steady = [started(0)] + [stats(2 * i, buffer=30.0) for i in range(1, 320)]
        self.assertTrue(all(run("drift", steady).values()))
        creeping = [started(0)] + [stats(2 * i, buffer=60.0 - i * 0.1) for i in range(1, 320)]
        self.assertFalse(run("drift", creeping)["audio buffer does not creep (< 1 ms per minute)"])

    def test_drift_needs_enough_time(self):
        short = [started(0)] + [stats(2 * i) for i in range(1, 20)]
        self.assertFalse(run("drift", short)["ran at least 8 minutes"])

    def test_usb2_detection(self):
        self.assertTrue(run("usb2", [started(0, speed="High")])["link reported as USB 2 or slower"])
        self.assertFalse(run("usb2", [started(0, speed="Super")])["link reported as USB 2 or slower"])

    def test_usb2_speed_that_windows_did_not_read_is_left_to_the_person(self):
        events = check.parse_log(started(0, speed="None"))
        self.assertTrue(all(ok for _, ok, _ in check.check_usb2(events, "win32")))
        self.assertFalse(all(ok for _, ok, _ in check.check_usb2(events, "darwin")))

    def test_scaling_and_mode_lock(self):
        statuses = [line(i, "status", text=f"Scaling: {m}") for i, m in enumerate(["fill", "stretch", "integer", "1:1", "fit"])]
        statuses += [line(10 + i, "status", text=f"Aspect: {a}") for i, a in enumerate(["16:9", "4:3", "source"])]
        self.assertTrue(all(run("scaling", statuses).values()))
        modes = [started(0, mode="a"), started(5, mode="b"), line(9, "status", text="Mode: automatic"), started(10, mode="a")]
        self.assertTrue(all(run("mode_lock", modes).values()))

    def test_tcc_sequence(self):
        lines = [line(0, "permissions", camera="NotDetermined"), line(4, "permissions", camera="Granted"), started(5)]
        self.assertTrue(all(run("tcc", lines).values()))
        already = [line(0, "permissions", camera="Granted"), started(1)]
        self.assertFalse(run("tcc", already)["camera permission began as NotDetermined"])


class InstructionTests(unittest.TestCase):
    def test_every_step_names_the_quit_keys_of_the_system(self):
        for step in check.STEPS:
            with self.subTest(step=step):
                mac = check.instructions_for(step, "darwin")
                windows = check.instructions_for(step, "win32")
                self.assertIn("Quit with Cmd-Q.", mac)
                self.assertIn("Quit with Ctrl+Q.", windows)
                self.assertNotIn("{", mac + windows)
                self.assertNotIn("Cmd", windows)
                self.assertNotIn("MacBook", windows)

    def test_bundle_permission_step_is_mac_only(self):
        self.assertFalse(check.is_available("tcc", "win32"))
        self.assertTrue(check.is_available("tcc", "darwin"))
        marked = [text for text in check.step_list("win32") if text.endswith("(macOS only)")]
        self.assertEqual([text.split()[0] for text in marked], ["tcc"])


if __name__ == "__main__":
    unittest.main()
