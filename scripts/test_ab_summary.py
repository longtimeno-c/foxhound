"""Regression tests for the A/B summary, with no game files. The log lines are made
from the format strings in the Rust code itself (read from crates/victory-gpu), so a
changed line there fails here."""

from contextlib import redirect_stdout
from io import StringIO
from pathlib import Path
from tempfile import TemporaryDirectory
import re
import sys
import unittest

sys.path.insert(0, str(Path(__file__).resolve().parent))  # (python -I leaves the script's folder out)
from importlib import import_module  # noqa: E402

ab = import_module("ab-summary")

GPU = Path(__file__).resolve().parent.parent / "crates" / "victory-gpu" / "src"


def rust_format(file, marker):
    """The Rust string literal in `file` that holds `marker`, with its line continuations joined."""
    text = (GPU / file).read_text(encoding="utf-8")
    at = text.index(marker)
    begin = at
    while not (text[begin] == '"' and text[begin - 1] != "\\"):
        begin -= 1
    end = at
    while not (text[end] == '"' and text[end - 1] != "\\"):
        end += 1
    return re.sub(r"\\\r?\n\s*", "", text[begin + 1:end])


def fill(template, *values):
    """`template` with its {..} placeholders replaced by `values` in order (0 for those left)."""
    values = list(values)

    def one(_):
        return str(values.pop(0)) if values else "0"

    return re.sub(r"\{[^{}]*\}", one, template)


def line(second, target, message, colour=False):
    """A line as tracing's default format writes it (UTC time stamp, level, target), with or without colour."""
    stamp = "2026-12-01T10:%02d:%02d.123456Z" % (second // 60, second % 60)
    if colour:
        return "\x1b[2m%s\x1b[0m \x1b[32m INFO\x1b[0m \x1b[2m%s\x1b[0m\x1b[2m:\x1b[0m %s" % (stamp, target, message)
    return "%s  INFO %s: %s" % (stamp, target, message)


FRAME_TIMES = rust_format("host.rs", "frame times: {} frames")
FPS = rust_format("host.rs", "fps, {ms:.1} ms/frame")
PREPARING = rust_format("host.rs", "preparing per frame, the submitting thread")
PRELUDES = rust_format("host.rs", "the lists' preludes per frame: {")
SENDER = rust_format("host.rs", "the thread that sends prepared submissions, per frame (VICTORY_SUBMIT_SPLIT): {")
CARD_STEPS = rust_format("host/card_steps.rs", "steps done on the card instead of waiting")
GUARDS = rust_format("host/card_steps.rs", "VICTORY_PLACED_READS guards, per frame")
SAFE = rust_format("host/card_steps.rs", "VICTORY_PLACED_SAFE, per frame")
THIN = rust_format("list/thin.rs", "list calls translated by threads of ours per frame")
TABLE_MEMO = rust_format("draw/table_memo.rs", "table entries read where the title has them")
CARD_SMALL = rust_format("card_small.rs", "small title buffers on the card (below {}")
CARD_COPIES = rust_format("host.rs", "host copies in the card's memory: {}")
SIEVE = rust_format("host/sieve.rs", "refresh flushes on several threads per frame (VICTORY_REFRESH_SIEVE={})")


def run_log(variant, run, frame_ms, submitting_ms, vram_mib, colour=False, header=True, benchmark=True):
    """A run of 60 s measured after a 10 s warm-up: slow frames in the warm-up, `frame_ms` after it."""
    out = []
    if header:
        out.append("# ab-test variant=%s run=%d warmup=10 seconds=60 measure_from=2026-12-01T10:00:00.000Z "
                   "stopped=2026-12-01T10:01:10.000Z ended_early=False" % (variant, run))
        out.append("# switches: VICTORY_BENCHMARK=1")
    out.append("Loading the title...")
    for s in range(0, 75):
        ms = 400.0 if s < 10 else frame_ms
        n = max(1, int(round(1000 / ms)))
        if benchmark:
            out.append(line(s, "victory_gpu::benchmark", "rendered frame intervals frame=%d intervals_us=%s" % (
                s * 30, ",".join(["%d" % (ms * 1000)] * n)), colour))
        out.append(line(s, "victory_gpu::frame_times", fill(FRAME_TIMES, n, "%.1f" % ms, "%.1f" % ms, "%.1f" % ms,
                                                             "%.1f" % ms, n if ms > 50 else 0, n if ms > 100 else 0),
                        colour))
        out.append(line(s, "victory_gpu::host", fill(PREPARING, "%.1f" % (submitting_ms if s >= 10 else 99.0)), colour))
        out.append(line(s, "victory_gpu::host::sieve", fill(SIEVE, "unset", "18.0", "17.6", "9.5", "45.0", "2.0", 12000, 11000,
                                                             "0.30", "40.0", 1000, "3.0", 20, "5.5", 40, 7, "6.43", 600,
                                                             "0.20", ""), colour))
        out.append(line(s, "victory_gpu::host", fill(PRELUDES, 40, "2.0", 0, "0.0", "off"), colour))
        out.append(line(s, "victory_gpu::host", fill(SENDER, "12.0", "6.5", "1.0", "0.4"), colour))
        out.append(line(s, "victory_gpu::host::card_steps", fill(CARD_STEPS, 2, "0.10", "0.20", "1.0", "3.0", 0,
                                                                  "0.05", "0.30"), colour))
        out.append(line(s, "victory_gpu::host::card_steps", fill(GUARDS, "0.01", "0.10", "0.20", "0.00", "0.00",
                                                                  "0.00", "0.50"), colour))
        out.append(line(s, "victory_gpu::host::card_steps", fill(SAFE, "0.01", "0.02", "0.03", "0.00", "0.00", "0.00",
                                                                  "0.00", "0.10", "0.05", "0.00", "0.40", "1.5", "0.00",
                                                                  "0.20"), colour))
        out.append(line(s, "victory_gpu::benchmark", "video memory sample frame=%d local_budget_mib=11000 "
                        "local_use_mib=%d shared_budget_mib=16000 shared_use_mib=300 game_textures_mib=4000" % (
                            s * 30, vram_mib if s >= 10 else 1), colour))
        out.append(line(s, "victory_gpu::residency", "host memory sample frame=%d physical_free_mib=9000 "
                        "available_commit_mib=12000 under_commit_limit_mib=12000 process_private_commit_mib=27000" % (
                            s * 30), colour))
        out.append(line(s, "victory_gpu::benchmark", "submission sample frame=%d frames=30 fps=29.9 "
                        "draws_per_frame=6000 submit_cpu_ms_per_frame=%.3f gpu_wait_ms_per_frame=1.5" % (
                            s * 30, submitting_ms), colour))
        out.append(line(s, "victory_gpu::list::thin", fill(THIN, 60000, "400.0", "200.0", "350.0"), colour))
        out.append(line(s, "victory_gpu::host", fill(TABLE_MEMO, 1, 50000, 40000, "80.0", 5000, 100, 3000, 500, 0, 1400, 200, 300), colour))
        if s % 5 == 0:
            out.append(line(s, "victory_gpu::host", fill(CARD_COPIES, 5000, 400, 300, "2.5", 120, 40, 2, "0.1", "0.5",
                                                         "0.2"), colour))
            out.append(line(s, "victory_gpu::host", fill(CARD_SMALL, 64, 64, 3900, "255.6", "2.1", 0, "0.0", 0, "0.0",
                                                         *["1.00 ms 0.30 MB 600 calls"] * 5, "0.50", "28.0"), colour))
            out.append(line(s, "victory_gpu::host", fill(FPS, "29.9", "%.1f" % frame_ms, "28.0", "3.0", "40.0", "1.0",
                                                  "5.0", "40.0", "0.5", "1.0", 6000), colour))
    # After the stop: must not count.
    if benchmark:
        out.append(line(80, "victory_gpu::benchmark", "rendered frame intervals frame=9999 intervals_us=900000", colour))
    return "\n".join(out) + "\n"


class AbSummaryTest(unittest.TestCase):
    def write(self, folder, name, text):
        (Path(folder) / name).write_text(text, encoding="utf-8")

    def summary(self, folder, **kw):
        out = StringIO()
        with redirect_stdout(out):
            self.assertEqual(ab.summarise([folder], **kw), 0)
        return out.getvalue()

    def test_every_counter_matches_its_rust_line(self):
        with TemporaryDirectory() as temp:
            path = Path(temp) / "01-base.log"
            path.write_text(run_log("base", 1, 33.3, 30.0, 9000), encoding="utf-8")
            run = ab.read_run(path)
        for label, *_ in ab.COUNTERS:
            self.assertTrue(run.values[label], "no line matched: " + label)
        self.assertAlmostEqual(run.values["placed reads: guard refusals/frame"][0], 0.30)
        self.assertAlmostEqual(run.values["list translation (THIN), CPU ms/frame"][0], 400.0)
        self.assertAlmostEqual(run.values["table entries skipped or would be/frame"][0], 40000)
        self.assertAlmostEqual(run.values["placed safe: refusals/frame"][0], 0.06)
        self.assertAlmostEqual(run.values["placed safe: waits/frame"][0], 0.15)
        self.assertEqual(run.values["small card copies (count)"][0], 3900)
        self.assertEqual(run.values["sending thread worked, ms/frame"][0], 6.5)
        self.assertAlmostEqual(run.values["refresh flushes wide, ms/frame"][0], 17.6)
        self.assertAlmostEqual(run.values["  of it after the last piece, ms"][0], 9.5)
        self.assertAlmostEqual(run.values["  spread evenly would be, ms"][0], 6.43)
        self.assertEqual(run.values["on the GPU (frame line), ms/frame"][0], 40.0)
        self.assertEqual(run.values["draws per frame"][0], 6000)
        self.assertEqual(run.values["preludes by submitting thread, ms"][0], 2.0)
        self.assertEqual(run.values["card sides taken+recorded, ms/frame"][0], 0.5)

    def test_warmup_and_stop_left_out(self):
        with TemporaryDirectory() as temp:
            path = Path(temp) / "01-base.log"
            path.write_text(run_log("base", 1, 40.0, 30.0, 9000, colour=True), encoding="utf-8")
            run = ab.read_run(path)
        self.assertEqual(run.variant, "base")
        self.assertTrue(run.intervals)
        self.assertEqual(max(run.intervals), 40.0)   # no 400 ms warm-up frames, no 900 ms frame after the stop
        self.assertEqual(max(run.values["submitting thread, ms/frame"]), 30.0)
        self.assertEqual(min(run.values["VRAM in use, MiB (mean)"]), 9000)
        # Seconds 10..70 measured.
        self.assertAlmostEqual(run.span, 61.0, delta=1.5)

    def test_table_compares_with_the_first_variant(self):
        with TemporaryDirectory() as temp:
            # A B B A: B's frames 10 % shorter, its submitting thread 3 % shorter (noise), VRAM the same.
            self.write(temp, "01-base.log", run_log("base", 1, 40.0, 30.0, 9000))
            self.write(temp, "02-fast.log", run_log("fast", 2, 36.0, 29.1, 9000))
            self.write(temp, "03-fast.log", run_log("fast", 3, 36.0, 29.1, 9000))
            self.write(temp, "04-base.log", run_log("base", 4, 40.0, 30.0, 9000))
            text = self.summary(temp)
        self.assertIn("A/B summary of 4 runs: base 2, fast 2", text)
        rows = {r.split("  ")[0]: r for r in text.splitlines()}
        self.assertRegex(rows["frame time median, ms"], r"40\.00\s+36\.00\s+-10\.0% better")
        self.assertRegex(rows["submitting thread, ms/frame"], r"30\.00\s+29\.10\s+-3\.0% noise")
        self.assertRegex(rows["VRAM in use, MiB (mean)"], r"9000\s+9000\s+\+0\.0% noise")
        self.assertIn("frames over 50 ms per minute", text)
        self.assertIn("fast against base, beyond noise: frame time median, ms -10.0% better", text)

    def test_slower_marked_worse_and_long_frames_counted(self):
        with TemporaryDirectory() as temp:
            self.write(temp, "01-base.log", run_log("base", 1, 33.0, 30.0, 9000))
            self.write(temp, "02-slow.log", run_log("slow", 2, 60.0, 30.0, 9000))
            text = self.summary(temp)
        rows = {r.split("  ")[0]: r for r in text.splitlines()}
        self.assertRegex(rows["frame time p99, ms"], r"WORSE")
        # 60 ms frames: 16 a second, all over 50 ms; 61 s measured.
        over = float(rows["frames over 50 ms per minute"].split()[7])
        self.assertAlmostEqual(over, 16 * 60, delta=40)

    def test_without_benchmark_lines_the_seconds_are_used(self):
        with TemporaryDirectory() as temp:
            self.write(temp, "a.log", run_log("a", 1, 40.0, 30.0, 9000, header=False, benchmark=False))
            self.write(temp, "b.log", run_log("b", 2, 50.0, 30.0, 9000, header=False, benchmark=False))
            # No header: named by the file; the warm-up counts from the first frame-time line.
            text = self.summary(temp, warmup=10)
        self.assertIn("per-second figures used", text)
        rows = {r.split("  ")[0]: r for r in text.splitlines()}
        self.assertRegex(rows["frame time median, ms ~"], r"40\.00\s+50\.00\s+\+25\.0% WORSE")


if __name__ == "__main__":
    unittest.main()
