#!/usr/bin/env python3
"""Checks a PortaCap hardware-test log.

The app logs lines like:
    2026-11-22T18:50:28.348448Z  INFO hwtest event="signal" presence="live"
`scripts/hwtest.sh` (macOS) or `scripts/hwtest.ps1` (Windows) records them while a person does
the steps in docs/HARDWARE_TESTS.md, then runs this file to say what passed. Instructions use
the wording of the system this runs on. Python 3.10 or newer, standard library only.

    check.py list                    steps and what each asks you to do
    check.py instructions <step>     the steps to perform
    check.py check <step> <logfile>  PASS/FAIL per rule; exit code 1 on any FAIL
"""

import codecs
import re
import statistics
import sys
from datetime import datetime

LINE = re.compile(r"^(?P<time>\d{4}-\d\d-\d\dT[\d:.]+Z)\s+INFO\s+hwtest\s+(?P<rest>.*)$")
FIELD = re.compile(r'(\w+)=("(?:[^"\\]|\\.)*"|\w+\("(?:[^"\\]|\\.)*"\)|\[[^\]]*\]|\S+)')
ANSI = re.compile(r"\x1b\[[0-9;]*m")


def read_log(path):
    """The text of a log file. The app writes UTF-8; Windows PowerShell's own redirection
    (`>`, `Tee-Object`) rewrites it as UTF-16 with a byte order mark, so that is read too."""
    with open(path, "rb") as log:
        data = log.read()
    is_utf16 = data.startswith((codecs.BOM_UTF16_LE, codecs.BOM_UTF16_BE))
    return data.decode("utf-16" if is_utf16 else "utf-8-sig", errors="replace")


def parse_log(text):
    """Returns a list of event dicts: 'event', 't' (seconds), and every other field as text."""
    events = []
    for raw in text.splitlines():
        match = LINE.match(ANSI.sub("", raw))
        if not match:
            continue
        seconds = datetime.strptime(match["time"], "%Y-%m-%dT%H:%M:%S.%fZ").timestamp()
        fields = {key: unquote(value) for key, value in FIELD.findall(match["rest"])}
        if "event" in fields:
            fields["t"] = seconds
            events.append(fields)
    return events


def unquote(value):
    wrapped = re.fullmatch(r"Some\((.*)\)", value)  # Some(High) -> High, Some("x") -> x
    if wrapped:
        return unquote(wrapped.group(1))
    inner = re.fullmatch(r'\w+\("(.*)"\)', value)  # Name("x") -> x
    if inner:
        return inner.group(1)
    if len(value) >= 2 and value[0] == value[-1] == '"':
        return value[1:-1].replace('\\"', '"')
    return value


def number(event, key):
    try:
        return float(event[key])
    except (KeyError, ValueError):
        return None


def of_kind(events, kind):
    return [event for event in events if event["event"] == kind]


def in_order(events, wanted):
    """True if `wanted` (list of predicates) match events in this order, gaps allowed."""
    position = 0
    for event in events:
        if position < len(wanted) and wanted[position](event):
            position += 1
    return position == len(wanted)


def detail_unless_none(value):
    return "" if value in (None, "None") else value


def rule(name, ok, detail=""):
    return (name, bool(ok), detail)


def lost_pictures(event):
    """Dropped frames whose picture never reached the screen. Logs from before 2026-11-24 only
    have `skipped` (every dropped frame, including copies of a picture shown anyway); use it."""
    value = number(event, "lost_pictures")
    return value if value is not None else number(event, "skipped")


def lost_outside_fullscreen_switches(events, stats):
    """Lost pictures in `stats`, leaving out the ones in the stats interval of a full-screen
    switch and the interval after it. macOS animates the switch and holds the window's
    drawing meanwhile, which drops pictures the app cannot keep (seen 2026-11-24: about 33
    per switch). Returns (counted, left out)."""
    switches = [e["t"] for e in of_kind(events, "fullscreen")]
    counted = left_out = 0.0
    for index in range(1, len(stats)):
        previous, current = stats[index - 1], stats[index]
        added = (lost_pictures(current) or 0) - (lost_pictures(previous) or 0)
        start = stats[index - 2]["t"] if index >= 2 else previous["t"]
        if any(start < t <= current["t"] for t in switches):
            left_out += added
        else:
            counted += added
    if stats:
        counted += lost_pictures(stats[0]) or 0
    return counted, left_out


def stats_after(events, start_time):
    return [e for e in of_kind(events, "stats") if e["t"] >= start_time]


# ----- the steps ---------------------------------------------------------------------


def lost_pictures_rule(events, stats, last):
    if lost_pictures(last) is None:
        return rule("lost pictures <= 30", False, "no stats")
    counted, left_out = lost_outside_fullscreen_switches(events, stats)
    detail = f"{counted:.0f}; {left_out:.0f} more during full-screen switches; dropped frames incl. copies: {last.get('skipped')}"
    return rule("lost pictures <= 30", counted <= 30, detail)


def check_baseline(events):
    started = of_kind(events, "capture_started")
    if not started:
        return [rule("capture started", False, "no capture_started event")]
    first = started[0]
    fps = number(first, "fps") or 60.0
    stats = stats_after(events, first["t"])
    arrival = [number(e, "arrival_fps") for e in stats if number(e, "arrival_fps") is not None]
    last = stats[-1] if stats else {}
    return [
        rule("capture started", True, f'{first.get("device")} {first.get("mode")}'),
        rule("mode was granted exactly", first.get("outcome") == "Exact", first.get("outcome", "")),
        rule("audio running", first.get("audio_running") == "true", detail_unless_none(first.get("audio_problem"))),
        rule("at least 3 stats lines (use PORTACAP_LOG_STATS)", len(stats) >= 3, f"{len(stats)} lines"),
        rule(
            "arrival fps within 5% of the mode",
            arrival and statistics.median(arrival) >= 0.95 * fps,
            f"median {statistics.median(arrival):.1f} of {fps:.1f}" if arrival else "no data",
        ),
        rule("audio underruns <= 2", number(last, "audio_underruns") is not None and number(last, "audio_underruns") <= 2, f'{last.get("audio_underruns")}'),
        lost_pictures_rule(events, stats, last),
        rule("signal reached live", any(e.get("presence") == "live" for e in of_kind(events, "signal"))),
        rule("no capture_failed", not of_kind(events, "capture_failed")),
    ]


def check_hotplug(events):
    devices = of_kind(events, "devices")
    counts = [int(e["count"]) for e in devices if e.get("count", "").isdigit()]
    started = of_kind(events, "capture_started")
    full = max(counts) if counts else 0
    dropped_at = next((e["t"] for e in devices if int(e["count"]) < full), None)
    back_at = next((e["t"] for e in devices if dropped_at and e["t"] > dropped_at and int(e["count"]) == full), None)
    restarted = [e for e in started if back_at and e["t"] >= back_at]
    after = stats_after(events, restarted[0]["t"]) if restarted else []
    fps = number(started[0], "fps") if started else None
    return [
        rule("device list showed the unplug", dropped_at is not None, f"counts {counts}"),
        rule("app reported the device lost", bool(of_kind(events, "device_lost"))),
        rule("device list showed the replug", back_at is not None),
        rule("capture restarted by itself after replug", bool(restarted)),
        rule(
            "video flows again at the source rate",
            bool(after) and fps is not None and statistics.median(number(e, "arrival_fps") or 0 for e in after) >= 0.9 * fps,
            f"{len(after)} stats lines after restart",
        ),
        rule("audio running after replug", bool(restarted) and restarted[-1].get("audio_running") == "true", restarted[-1].get("audio_problem", "") if restarted else ""),
    ]


def check_signal(events):
    signals = [e.get("presence") for e in of_kind(events, "signal")]
    wanted = [
        lambda e: e.get("presence") == "live",
        lambda e: e.get("presence") in ("no_frames", "black"),
        lambda e: e.get("presence") == "live",
    ]
    return [
        rule("live -> no picture -> live", in_order(of_kind(events, "signal"), wanted), " -> ".join(signals)),
        rule("no crash or capture_failed", not of_kind(events, "capture_failed")),
    ]


def check_fullscreen(events):
    relevant = [e for e in events if e["event"] in ("fullscreen", "pointer")]
    enter = next((e for e in relevant if e["event"] == "fullscreen" and e.get("state") == "enter"), None)
    hidden = next((e for e in relevant if e["event"] == "pointer" and e.get("state") == "hidden"), None)
    delay = hidden["t"] - enter["t"] if enter and hidden else None
    order = [
        lambda e: e["event"] == "fullscreen" and e.get("state") == "enter",
        lambda e: e["event"] == "pointer" and e.get("state") == "hidden",
        lambda e: e["event"] == "pointer" and e.get("state") == "shown",
        lambda e: e["event"] == "fullscreen" and e.get("state") == "leave",
    ]
    return [
        rule("enter -> pointer hides -> pointer returns -> leave", in_order(relevant, order), " ".join(f'{e["event"]}:{e.get("state")}' for e in relevant)),
        # The app hides the pointer 2 s after the last mouse move, and the mouse may already have
        # been still before full screen began, so the first hide can come right after entering.
        rule("pointer hid within 8 s of entering (still mouse)", delay is not None and 0.0 <= delay <= 8.0, f"{delay:.1f} s" if delay is not None else "never"),
    ]


def check_drift(events):
    started = of_kind(events, "capture_started")
    stats = stats_after(events, started[0]["t"]) if started else of_kind(events, "stats")
    if len(stats) < 2:
        return [rule("enough stats lines", False, f"{len(stats)} lines; run longer with PORTACAP_LOG_STATS=2")]
    span = stats[-1]["t"] - stats[0]["t"]
    buffers = [number(e, "audio_buffer_ms") for e in stats]
    minutes = [(e["t"] - stats[0]["t"]) / 60 for e in stats]
    slope = statistics.linear_regression(minutes, buffers).slope if len(stats) > 2 else 0.0
    underruns = number(stats[-1], "audio_underruns") - number(stats[0], "audio_underruns")
    fps = number(started[0], "fps") if started else 60.0
    arrival = statistics.mean(number(e, "arrival_fps") for e in stats)
    lost = lost_pictures(stats[-1]) - lost_pictures(stats[0])
    return [
        rule("ran at least 8 minutes", span >= 480, f"{span / 60:.1f} min"),
        rule("no new audio underruns (<= 2)", underruns <= 2, f"{underruns:.0f} new"),
        rule("audio buffer does not creep (< 1 ms per minute)", abs(slope) < 1.0, f"{slope:+.2f} ms/min, range {min(buffers):.0f}-{max(buffers):.0f} ms"),
        rule("audio buffer stays in 5-150 ms", min(buffers) >= 5 and max(buffers) <= 150),
        rule("arrival fps within 1% of the mode", abs(arrival - fps) <= 0.01 * fps, f"{arrival:.2f} of {fps:.2f}"),
        rule("lost pictures < 0.1% of frames", lost <= 0.001 * fps * span, f"{lost:.0f} in {span:.0f} s"),
    ]


def check_usb2(events, platform=None):
    started = of_kind(events, "capture_started")
    speed = started[-1].get("usb_speed") if started else None
    if speed == "None" and (platform or sys.platform) == "win32":
        # Where Windows gives no link speed, the app guesses from the mode list, and the log
        # does not show the guess.
        speed_rule = rule("INFO (judge yourself): link speed not read; is the USB 2 warning shown?", True, "usb_speed=None")
    else:
        speed_rule = rule("link reported as USB 2 or slower", speed in ("High", "Full", "Low"), f"usb_speed={speed}")
    return [
        rule("capture started", bool(started)),
        speed_rule,
        rule("INFO (judge yourself): mode chosen", True, started[-1].get("mode", "") if started else ""),
    ]


def check_av_sync(events):
    values = []
    for e in of_kind(events, "status"):
        found = re.match(r"Audio offset ([+-]\d+) ms", e.get("text", ""))
        if found:
            values.append(int(found.group(1)))
    return [
        rule("offset was raised and lowered", any(b > a for a, b in zip(values, values[1:])) and any(b < a for a, b in zip(values, values[1:])), f"offsets {values}"),
        rule("INFO: final offset to note in STATUS.md", True, f"{values[-1]:+d} ms" if values else "none"),
    ]


def check_scaling(events):
    texts = [e.get("text", "") for e in of_kind(events, "status")]
    scaling = {t.split(": ", 1)[1] for t in texts if t.startswith("Scaling: ")}
    aspect = {t.split(": ", 1)[1] for t in texts if t.startswith("Aspect: ")}
    return [
        rule("all 5 scaling modes shown", scaling >= {"fit", "fill", "stretch", "integer", "1:1"}, ", ".join(sorted(scaling))),
        rule("all 3 aspect overrides shown", aspect >= {"source", "16:9", "4:3"}, ", ".join(sorted(aspect))),
    ]


def check_mode_lock(events):
    started = of_kind(events, "capture_started")
    modes = [e.get("mode") for e in started]
    texts = [e.get("text", "") for e in of_kind(events, "status")]
    return [
        rule("at least 2 different modes started", len(set(modes)) >= 2, f"{len(set(modes))} distinct"),
        rule("automatic mode restored", "Mode: automatic" in texts),
        rule("no capture_failed", not of_kind(events, "capture_failed")),
        rule("every mode change ended with audio running", all(e.get("audio_running") == "true" for e in started)),
    ]


def check_ms2109(events):
    started = of_kind(events, "capture_started")
    return [
        rule("audio descriptor fix was applied", bool(of_kind(events, "audio_quirk"))),
        rule("audio running", bool(started) and started[-1].get("audio_running") == "true"),
    ]


def check_tcc(events):
    permissions = [e.get("camera") for e in of_kind(events, "permissions")]
    started = of_kind(events, "capture_started")
    return [
        rule("camera permission began as NotDetermined", bool(permissions) and permissions[0] == "NotDetermined", " -> ".join(permissions)),
        rule("then became Granted", "Granted" in permissions),
        rule("capture started after the prompt", bool(started)),
        rule("audio running (microphone prompt answered)", bool(started) and started[0].get("audio_running") == "true"),
    ]


def check_presentation(events):
    # The last start is the mode in force at the end; the person may switch mode first.
    started = of_kind(events, "capture_started")
    stats = stats_after(events, started[-1]["t"]) if started else []
    if len(stats) < 5:
        return [rule("enough stats lines", False, f"{len(stats)}")]
    fps = number(started[-1], "fps")
    p95 = [number(e, "latency_p95_ms") for e in stats if number(e, "latency_p95_ms") is not None]
    arrival = statistics.mean(number(e, "arrival_fps") for e in stats)
    return [
        rule("arrival fps within 1% of the mode", abs(arrival - fps) <= 0.01 * fps, f"{arrival:.2f} of {fps:.2f}"),
        rule("arrival-to-draw p95 under one frame (16.7 ms)", bool(p95) and statistics.median(p95) < 16.7, f"median p95 {statistics.median(p95):.1f} ms" if p95 else "no data"),
        rule("lost pictures <= 1% of frames", lost_pictures(stats[-1]) <= 0.01 * fps * (stats[-1]["t"] - stats[0]["t"]), f'{stats[-1].get("lost_pictures", stats[-1].get("skipped"))}'),
    ]


STEPS = {
    "baseline": (
        "Plain run with the stick",
        "Start the app, watch the picture and listen for 30 seconds. Do not touch anything. Quit with {quit}.",
        check_baseline,
    ),
    "hotplug": (
        "Unplug and replug the stick (M1, M2)",
        "Wait for the picture. Unplug the stick's USB cable. Wait 5 seconds. Plug it back in the same port. Wait for the picture. Quit with {quit}.",
        check_hotplug,
    ),
    "signal": (
        "Lose and regain the HDMI signal (M4 help screen)",
        "Wait for the picture. Unplug the HDMI cable from the console side (or turn the console off) for 10 seconds, note whether the help text appears, then restore it. Quit with {quit}.",
        check_signal,
    ),
    "fullscreen": (
        "Full screen and pointer hide (M4)",
        "Press F. Leave the mouse completely still for 5 seconds. Move the mouse. Press Esc. Quit with {quit}.",
        check_fullscreen,
    ),
    "drift": (
        "Ten-minute audio and video stability (M3)",
        "Start the step and leave the app untouched for at least 10 minutes with the console playing sound. Quit with {quit}.",
        check_drift,
    ),
    "usb2": (
        "USB 2 link detection (M5)",
        "Plug the stick into a USB 2 port or a USB 2 hub. Wait for the picture and for any USB 2 warning in the status bar (press I if it is hidden). Quit with {quit}.",
        check_usb2,
    ),
    "av_sync": (
        "Audio/video sync keys (M3)",
        "With a game or test video that shows a clap or beep: press ] three times, then [ six times, then ] three times. Note which offset looks best. Quit with {quit}.",
        check_av_sync,
    ),
    "scaling": (
        "All scaling modes and aspects (M4)",
        "Press S five times (watch each mode; judge whether Integer looks crisp) and A three times. Quit with {quit}.",
        check_scaling,
    ),
    "mode_lock": (
        "Lock and release a video mode (M2)",
        "Press V three times (each press restarts capture in the next mode). Then press Shift-V. Quit with {quit}.",
        check_mode_lock,
    ),
    "ms2109": (
        "MS2109 audio descriptor fix (M3; needs an MS2109 stick)",
        "Plug in the MS2109 stick only. Start the app and check there is sound. Quit with {quit}.",
        check_ms2109,
    ),
    "tcc": (
        "Bundle and permission prompts (M6)",
        "The script resets PortaCap's camera and microphone permission, then opens the signed app. Answer both prompts with Allow. Quit with {quit}.",
        check_tcc,
    ),
    "presentation": (
        "Frame presentation on a 120 Hz screen (spec open question)",
        "Run on the MacBook's built-in ProMotion display with the stick at 60 fps for 2 minutes. Do not touch anything. Quit with {quit}.",
        check_presentation,
    ),
}


# Steps that test something only macOS has.
MACOS_ONLY = {"tcc"}

# Wording for Windows, where the shared instructions name Mac hardware.
WINDOWS_INSTRUCTIONS = {
    "presentation": "Set a screen to 120 Hz or more (Settings > System > Display > Advanced display), put the window on it, and run the stick at 60 fps for 2 minutes. Do not touch anything. Quit with {quit}.",
}


def is_available(step, platform):
    return not (platform == "win32" and step in MACOS_ONLY)


def instructions_for(step, platform):
    """What the person has to do for `step` on `platform` (a `sys.platform` value)."""
    instructions = STEPS[step][1]
    if platform == "win32":
        instructions = WINDOWS_INSTRUCTIONS.get(step, instructions)
    return instructions.replace("{quit}", "Ctrl+Q" if platform == "win32" else "Cmd-Q")


def step_list(platform):
    """One line per step: name and title."""
    return [
        f"{name:14} {title}" + ("" if is_available(name, platform) else " (macOS only)")
        for name, (title, _, _) in STEPS.items()
    ]


def main(argv):
    # A Windows console or pipe may be unable to show some character of a device name.
    if hasattr(sys.stdout, "reconfigure"):
        sys.stdout.reconfigure(errors="replace")
    if len(argv) >= 2 and argv[1] == "list":
        print("\n".join(step_list(sys.platform)))
        return 0
    if len(argv) == 3 and argv[1] == "instructions" and argv[2] in STEPS:
        step = argv[2]
        if not is_available(step, sys.platform):
            print(f"step {step} tests something only macOS has; on Windows see docs/WINDOWS_TESTS.md", file=sys.stderr)
            return 2
        print(f"{STEPS[step][0]}\n\n{instructions_for(step, sys.platform)}")
        return 0
    if len(argv) == 4 and argv[1] == "check" and argv[2] in STEPS:
        events = parse_log(read_log(argv[3]))
        print(f"step {argv[2]}: {len(events)} hwtest events in {argv[3]}")
        failed = 0
        for name, ok, detail in STEPS[argv[2]][2](events):
            failed += not ok
            print(f"  {'PASS' if ok else 'FAIL'}  {name}" + (f"  [{detail}]" if detail else ""))
        print("RESULT:", "FAIL" if failed else "PASS")
        return 1 if failed else 0
    print(__doc__)
    return 2


if __name__ == "__main__":
    sys.exit(main(sys.argv))
