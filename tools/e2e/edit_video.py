#!/usr/bin/env python3
"""TEST HARNESS ONLY — edit the recorded walk into a short MP4.

Inputs: <work>/result.json (acts, waits, guidedSteps, videoStartEpochMs) and
<work>/video/e2e-walk.webm (recorded by walk.mjs).

Outputs: <work>/video/crucible-walkthrough.mp4 (H.264 1440x900 yuv420p,
faststart; the long waits with the work band visible are accelerated and the
rest plays at normal speed), chapters.json (chapter title -> second in the
edited video) and crucible-walkthrough.vtt (English subtitles, one cue per
step with the Guided text of the interface).

The ffmpeg binary comes from the imageio-ffmpeg package installed in a local
virtual environment (--venv, default CRUCIBLE_E2E_FFMPEG_VENV or
%TEMP%\\crucible-e2e-ffmpeg-venv); nothing is installed on the system and PATH
is not changed.
"""

from __future__ import annotations

import argparse
import json
import os
import re
import shutil
import subprocess
import sys
import tempfile
from pathlib import Path

DEFAULT_VENV = Path(
    os.environ.get(
        "CRUCIBLE_E2E_FFMPEG_VENV",
        str(Path(tempfile.gettempdir()) / "crucible-e2e-ffmpeg-venv"),
    )
)

TARGET_SECONDS = 180.0
MAX_FACTOR = 40.0


def ffmpeg_exe(venv: Path) -> str:
    candidates = [venv / "Scripts" / "python.exe", venv / "bin" / "python"]
    py = next((c for c in candidates if c.is_file()), None)
    if py is None:
        raise RuntimeError(f"no python in the virtual environment {venv}")
    probe = subprocess.run(
        [str(py), "-c", "import imageio_ffmpeg; print(imageio_ffmpeg.get_ffmpeg_exe())"],
        capture_output=True, text=True, encoding="utf-8", errors="replace",
    )
    if probe.returncode != 0:
        raise RuntimeError(
            f"imageio-ffmpeg is not installed in {venv}: {probe.stderr.strip()[:300]}"
        )
    exe = Path(probe.stdout.strip().splitlines()[-1])
    if not exe.is_file():
        raise RuntimeError(f"ffmpeg binary not found: {exe}")
    return str(exe)


def probe_duration(ffmpeg: str, video: Path) -> tuple[float, str]:
    res = subprocess.run(
        [ffmpeg, "-hide_banner", "-i", str(video)],
        capture_output=True, text=True, encoding="utf-8", errors="replace",
    )
    text = res.stderr or ""
    match = re.search(r"Duration:\s*(\d+):(\d+):(\d+(?:\.\d+)?)", text)
    if not match:
        raise RuntimeError("could not read the duration of the recorded video")
    hours, minutes, seconds = int(match.group(1)), int(match.group(2)), float(match.group(3))
    return hours * 3600 + minutes * 60 + seconds, text


def vtt_time(seconds: float) -> str:
    ms_total = max(0, int(round(seconds * 1000)))
    hours, rest = divmod(ms_total, 3600_000)
    minutes, rest = divmod(rest, 60_000)
    secs, ms = divmod(rest, 1000)
    return f"{hours:02d}:{minutes:02d}:{secs:02d}.{ms:03d}"


def main() -> int:
    parser = argparse.ArgumentParser(description="TEST HARNESS ONLY — edited MP4 of the walk")
    parser.add_argument("--work-dir", required=True)
    parser.add_argument("--venv", default=str(DEFAULT_VENV))
    parser.add_argument("--target-seconds", type=float, default=TARGET_SECONDS)
    args = parser.parse_args()

    work = Path(args.work_dir)
    result = json.loads((work / "result.json").read_text(encoding="utf-8"))
    video = work / "video" / "e2e-walk.webm"
    if not video.is_file():
        print(f"edit_video: no recorded video at {video}", file=sys.stderr)
        return 1
    ffmpeg = ffmpeg_exe(Path(args.venv))
    duration, probe_text = probe_duration(ffmpeg, video)
    video_start = float(result.get("videoStartEpochMs") or 0)

    def to_video_seconds(ms_value) -> float:
        if not isinstance(ms_value, (int, float)):
            return 0.0
        return max(0.0, min(duration, (ms_value - video_start) / 1000.0))

    # Long waits: the band was visible. Merge overlapping intervals.
    raw_waits = []
    for wait in result.get("waits") or []:
        start = to_video_seconds(wait.get("startMs"))
        end = to_video_seconds(wait.get("endMs"))
        if end - start >= 1.0:
            raw_waits.append((start, end))
    raw_waits.sort()
    waits: list[list[float]] = []
    for start, end in raw_waits:
        if waits and start <= waits[-1][1] + 0.25:
            waits[-1][1] = max(waits[-1][1], end)
        else:
            waits.append([start, end])

    wait_total = sum(e - s for s, e in waits)
    normal_total = max(0.0, duration - wait_total)
    if wait_total > 0:
        if normal_total < args.target_seconds:
            factor = wait_total / max(args.target_seconds - normal_total, 1.0)
        else:
            factor = MAX_FACTOR
        factor = max(2.0, min(MAX_FACTOR, factor))
        factor = round(factor, 2)
    else:
        factor = 1.0
    print(
        f"edit_video: source {duration:.1f} s, {len(waits)} wait interval(s) "
        f"({wait_total:.1f} s) accelerated x{factor}, normal {normal_total:.1f} s"
    )

    # Segments: normal speed between the waits, speed factor inside a wait.
    segments: list[tuple[float, float, float]] = []
    cursor = 0.0
    for start, end in waits:
        if start - cursor > 0.02:
            segments.append((cursor, start, 1.0))
        if end - start > 0.02:
            segments.append((start, end, factor))
        cursor = max(cursor, end)
    if duration - cursor > 0.02:
        segments.append((cursor, duration, 1.0))
    if not segments:
        segments = [(0.0, duration, 1.0)]

    def edited_seconds(original: float) -> float:
        t = max(0.0, min(duration, original))
        total = 0.0
        for start, end, speed in segments:
            if t >= end:
                total += (end - start) / speed
            elif t > start:
                total += (t - start) / speed
                break
            else:
                break
        return total

    edited_duration = edited_seconds(duration)

    # Build the filter graph: one trim/setpts per segment, then concat.
    parts = []
    labels = []
    for index, (start, end, speed) in enumerate(segments):
        label = f"[v{index}]"
        parts.append(
            f"[0:v]trim=start={start:.3f}:end={end:.3f},setpts=(PTS-STARTPTS)/{speed:.4f}{label}"
        )
        labels.append(label)
    parts.append(
        "".join(labels)
        + f"concat=n={len(labels)}:v=1:a=0,fps=30,scale=1440:900:flags=bicubic,format=yuv420p[vout]"
    )
    graph = ";".join(parts)

    out_mp4 = work / "video" / "crucible-walkthrough.mp4"
    command = [
        ffmpeg, "-y", "-hide_banner", "-loglevel", "error",
        "-i", str(video),
        "-filter_complex", graph,
        "-map", "[vout]",
        "-an",
        "-c:v", "libx264", "-preset", "veryfast", "-crf", "23",
        "-pix_fmt", "yuv420p",
        "-movflags", "+faststart",
        str(out_mp4),
    ]
    run = subprocess.run(command, capture_output=True, text=True, encoding="utf-8", errors="replace")
    if run.returncode != 0 or not out_mp4.is_file():
        print(f"edit_video: ffmpeg failed ({run.returncode}): {run.stderr[-1500:]}", file=sys.stderr)
        return 1

    # Chapters: one per act, in edited-video seconds.
    chapters = []
    acts = [a for a in (result.get("acts") or []) if isinstance(a, dict) and a.get("startMs")]
    acts.sort(key=lambda a: a.get("startMs"))
    for act in acts:
        start_video = (act["startMs"] - video_start) / 1000.0
        if start_video < 0 or start_video > duration + 2.0:
            continue
        title = str(act.get("title") or act.get("label") or act.get("method") or "act")
        chapters.append({
            "title": title,
            "start": round(edited_seconds(start_video), 2),
            "method": act.get("method") or "",
            "original_start": round(max(0.0, start_video), 2),
        })
    chapters.sort(key=lambda c: c["start"])
    (work / "video" / "chapters.json").write_text(
        json.dumps(chapters, ensure_ascii=False, indent=2), encoding="utf-8"
    )

    # English subtitles: one cue per step with its Guided text.
    steps = result.get("guidedSteps") or []
    act_list = [a for a in acts if a.get("startMs")]
    cues = []
    for index, step in enumerate(steps):
        title = str(step.get("title") or "")
        plain = str(step.get("plain") or "")
        method = str(step.get("method") or "")
        candidate = None
        if index == 0:
            candidate = next((a for a in act_list if a.get("method") == "run.create"), None)
        if candidate is None:
            prefix = f"Step {index + 1}"
            candidate = next(
                (a for a in act_list if str(a.get("label") or "").startswith(prefix)), None
            )
        if candidate is None:
            candidate = next((a for a in act_list if a.get("method") == method), None)
        if candidate is None:
            continue
        start_video = max(0.0, (candidate["startMs"] - video_start) / 1000.0)
        end_video = duration
        end_ms = candidate.get("endMs") or candidate["startMs"]
        if isinstance(end_ms, (int, float)):
            end_sec = max(start_video + 1.0, (end_ms - video_start) / 1000.0)
            end_video = min(duration, max(end_video if index + 1 < len(steps) else end_sec, end_sec))
        cues.append((edited_seconds(start_video), title, plain, index, end_video))

    # Cue end = start of the next step cue (or the captured end for the last).
    vtt_lines = ["WEBVTT", ""]
    for i, (start_edit, title, plain, index, fallback_end) in enumerate(cues):
        if i + 1 < len(cues):
            end_edit = max(start_edit + 1.5, cues[i + 1][0])
        else:
            end_edit = max(start_edit + 2.0, edited_duration)
        end_edit = min(edited_duration, end_edit)
        text = f"Step {index + 1}: {title}"
        if plain:
            text += "\n" + plain
        vtt_lines += [f"{vtt_time(start_edit)} --> {vtt_time(end_edit)}", text, ""]
    (work / "video" / "crucible-walkthrough.vtt").write_text(
        "\n".join(vtt_lines), encoding="utf-8"
    )

    size_mb = out_mp4.stat().st_size / (1024 * 1024)
    print(
        f"edit_video: written {out_mp4} ({edited_duration:.1f} s, {size_mb:.1f} MiB, "
        f"factor x{factor}, {len(chapters)} chapters, {len(cues)} subtitle cues)"
    )
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
