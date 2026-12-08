"""Puts the runs of an A/B test side by side (`scripts/ab-test.ps1`, docs/ab-testing.md):
per variant, the frame times and the counters the branches log, each compared with
the first variant, and differences under the noise level marked as noise.

    python -I scripts/ab-summary.py <results folder or .log files> [--warmup S] [--noise PCT]

Frame times come from the `victory_gpu::benchmark` "rendered frame intervals" lines
(`VICTORY_BENCHMARK=1`, which ab-test.ps1 sets): every frame's time. Without them the
per-second `victory_gpu::frame_times` lines are used, and the median and percentiles
are then averages of each second's (marked ~). The counters are the frame-rate lines
of crates/victory-gpu (host.rs, host/card_steps.rs, card_small.rs, residency.rs).

A log ab-test.ps1 wrote begins with "# ab-test variant=... measure_from=... stopped=...":
only lines from measure_from plus the warm-up to stopped count. Any other foxhound log
counts from its first frame-time line plus --warmup, and is named by its file. Only the
standard library is used.
"""

import argparse
import datetime
import re
import statistics
import sys
from pathlib import Path

ANSI = re.compile(r"\x1b\[[0-?]*[ -/]*[@-~]")
STAMP = re.compile(r"^\s*(\d{4}-\d\d-\d\dT\d\d:\d\d:\d\d)(\.\d+)?(Z|[+-]\d\d:?\d\d)?")
HEADER = re.compile(r"^# ab-test (.*)$")
NUM = r"(-?[\d.]+(?:e[+-]?\d+)?)"

INTERVALS = re.compile(r"\bintervals_us=([\d,]+)")
FRAME_TIMES = re.compile(
    r"frame times: (\d+) frames, median ([\d.]+) ms, p95 ([\d.]+), p99 ([\d.]+), longest ([\d.]+); "
    r"(\d+) over 50 ms, (\d+) over 100 ms")


def first(m):
    return float(m.group(1))


def placed_refusals(m):
    """The five refusals of the VICTORY_PLACED_READS guards line (its 2nd to 6th numbers)."""
    return sum(float(x) for x in m.groups()[1:6])


def placed_safe(first, last):
    """The sum of the VICTORY_PLACED_SAFE line's numbers first..last (1-based): refusals 1-7, waits 8-9."""
    def value(m):
        return sum(float(x) for x in re.findall(r"-?\d+\.\d+", m.group(1))[first - 1:last])
    return value


# The counters: (row label, pattern, value of a match, how runs' values are joined, lower is better).
# Each line's value is averaged over the measured part of a run ("max": the largest, "min": the least).
# `better` True: lower is better; False: higher is better; None: a counter to read, not to rank.
COUNTERS = [
    ("fps (frame-rate line)", re.compile(NUM + r" fps, [\d.]+ ms/frame \("), first, "mean", False),
    ("draws per frame", re.compile(r"\), " + NUM + r" draws/frame"), first, "mean", None),
    ("submitting thread, ms/frame", re.compile(r"preparing per frame, the submitting thread: " + NUM + r" ms"), first,
     "mean", True),
    ("preparing (frame line), ms/frame", re.compile(r"ms/frame \(" + NUM + r" preparing: copies"), first, "mean", True),
    ("  of it copies, ms/frame", re.compile(r"preparing: copies " + NUM + r" ms"), first, "mean", True),
    ("on the GPU (frame line), ms/frame", re.compile(r"MB; " + NUM + r" on the\s+GPU;"), first, "mean", True),
    ("submit cpu (benchmark), ms/frame", re.compile(r"\bsubmit_cpu_ms_per_frame=" + NUM), first, "mean", True),
    ("preludes by submitting thread, ms", re.compile(
        r"the lists' preludes per frame: [\d.]+ recorded by the submitting thread in " + NUM + r" ms"), first, "mean", True),
    ("preludes by sending thread, ms", re.compile(
        r"the lists' preludes per frame: .*? by the thread that sends in " + NUM + r" ms"), first, "mean", None),
    ("sending thread worked, ms/frame", re.compile(
        r"the thread that sends prepared submissions, per frame \(VICTORY_SUBMIT_SPLIT\): [\d.]+ sent, it worked " + NUM
        + r" ms"), first, "mean", None),
    ("waits for the sending thread, ms", re.compile(r"other submissions waited " + NUM + r" ms for it"), first, "mean",
     True),
    ("VRAM in use, MiB (mean)", re.compile(r"\blocal_use_mib=(\d+)"), first, "mean", True),
    ("VRAM in use, MiB (peak)", re.compile(r"\blocal_use_mib=(\d+)"), first, "max", True),
    ("VRAM budget, MiB", re.compile(r"\blocal_budget_mib=(\d+)"), first, "min", None),
    ("shared memory in use, MiB (peak)", re.compile(r"\bshared_use_mib=(\d+)"), first, "max", True),
    ("process commit, MiB (peak)", re.compile(r"\bprocess_private_commit_mib=(\d+)"), first, "max", True),
    ("commit left, MiB (lowest)", re.compile(r"\bavailable_commit_mib=(\d+)"), first, "min", False),
    # docs/placed-reads.md
    ("placed reads: fills moved/frame", re.compile(
        NUM + r" fills read where a copy at its place takes its bytes from \(VICTORY_PLACED_READS\)"), first, "mean",
     None),
    ("card steps refused+waited/frame", re.compile(NUM + r" submissions refused\s+and waited"), first, "mean", True),
    ("placed reads: guard refusals/frame", re.compile(
        r"VICTORY_PLACED_READS guards, per frame: " + NUM + r" fills not moved for a copy between copies in a row; "
        r"submissions\s+refused for " + NUM + r" a step on the CPU reading a copy's destination, " + NUM
        + r" a copy's source taken on the CPU\s+under flights, " + NUM + r" another host copy refreshed behind a copy, "
        + NUM + r" a moved fill reading another host\s+copy, " + NUM + r" a destination with no CPU's side"),
     placed_refusals, "mean", None),
    ("placed reads: WC copies declared/frame", re.compile(NUM + r" copies into write-combined memory declared written"),
     first, "mean", None),
    ("placed safe: refusals/frame", re.compile(r"VICTORY_PLACED_SAFE, per frame: (.*)"), placed_safe(1, 7), "mean", None),
    ("placed safe: waits/frame", re.compile(r"VICTORY_PLACED_SAFE, per frame: (.*)"), placed_safe(8, 9), "mean", None),
    # docs/macbox-ports.md: list translation's processor time, and VICTORY_TABLE_MEMO's line
    ("list translation (THIN), CPU ms/frame", re.compile(
        r"list calls translated by threads of ours per frame \(VICTORY_THIN\): [\d.]+ in " + NUM + r" ms"), first,
     "mean", True),
    ("table entries looked up/frame", re.compile(r"VICTORY_TABLE_MEMO=\w+\): " + NUM + r" looked up"), first, "mean",
     None),
    ("table entries skipped or would be/frame", re.compile(r"VICTORY_TABLE_MEMO=\w+\): [\d.]+ looked up, " + NUM
                                                          + r" stood as prepared"), first, "mean", None),
    ("table entries, ms/frame (all threads)", re.compile(r"the entries took " + NUM + r" ms on all threads"), first,
     "mean", True),
    # docs/card-buffers.md
    ("small card copies (count)", re.compile(r"small title buffers on the card \(below \d+ KiB; "
                                             r"VICTORY_CARD_BUFFERS_MIN_KB=\w+\): (\d+) copies"), first, "max", None),
    ("small card copies, MB", re.compile(r"small title buffers on the card .*?\): \d+ copies, " + NUM + r" MB"), first,
     "max", None),
    ("card sides taken+recorded, ms/frame", re.compile(
        r"taking and recording what goes up to card sides " + NUM + r" ms"), first, "mean", True),
    ("card copies: MB sent up/frame", re.compile(r"host copies in the card's memory: .*?per frame:\s+" + NUM
                                                 + r" MB sent up"), first, "mean", None),
    # docs/cpu3.md "Refreshes known to copy nothing": the flushes spread over the threads (VICTORY_REFRESH_SIEVE)
    ("refreshes, all lists' steps, ms/frame", re.compile(r"in the lists' steps \(refreshes " + NUM + r" in"), first, "mean",
     True),
    ("refresh flushes wide, ms/frame", re.compile(r"refresh flushes on several threads per frame \(VICTORY_REFRESH_SIEVE=\w+\): "
                                                  r"[\d.]+ flushes, " + NUM + r" ms"), first, "mean", True),
    ("  of it after the last piece, ms", re.compile(r"refresh flushes on several threads .*? ms on the submitting thread, "
                                                    + NUM + r" ms of it after"), first, "mean", True),
    ("  spread evenly would be, ms", re.compile(r"refresh flushes on several threads .*?\(or the longest piece\) " + NUM
                                                + r" ms"), first, "mean", None),
]


def seconds_of(stamp, fraction, zone):
    """Seconds since 1970 of a log line's time stamp (tracing writes UTC with a Z)."""
    t = datetime.datetime.strptime(stamp, "%Y-%m-%dT%H:%M:%S").replace(tzinfo=datetime.timezone.utc)
    s = t.timestamp() + (float(fraction) if fraction else 0.0)
    if zone and zone != "Z":
        sign = 1 if zone[0] == "+" else -1
        digits = zone[1:].replace(":", "")
        s -= sign * (int(digits[:2]) * 3600 + int(digits[2:]) * 60)
    return s


def parse_stamp_text(text):
    m = STAMP.match(text)
    return seconds_of(m.group(1), m.group(2), m.group(3)) if m else None


class Run:
    def __init__(self, path):
        self.path = Path(path)
        self.variant = self.path.stem
        self.fields = {}
        self.intervals = []    # ms, every frame
        self.seconds = []      # (frames, median, p95, p99, longest, over 50, over 100) per frame-times line
        self.values = {label: [] for label, *_ in COUNTERS}
        self.span = 0.0        # seconds measured (from the frame lines)


def read_run(path, warmup=None):
    """Reads one log: its variant, and the frame times and counters of its measured part."""
    run = Run(path)
    lines = []  # (time, text)
    now = None
    with open(path, encoding="utf-8", errors="replace") as f:
        for raw in f:
            line = ANSI.sub("", raw.rstrip("\r\n"))
            h = HEADER.match(line)
            if h:
                run.fields = dict(kv.split("=", 1) for kv in h.group(1).split() if "=" in kv)
                continue
            t = parse_stamp_text(line)
            if t is not None:
                now = t
            lines.append((now, line))

    run.variant = run.fields.get("variant", run.variant)
    wait = warmup if warmup is not None else float(run.fields.get("warmup", 20))
    start = parse_stamp_text(run.fields["measure_from"]) if "measure_from" in run.fields else None
    if start is None:
        start = next((t for t, line in lines if t is not None and "frame times:" in line), None)
    end = parse_stamp_text(run.fields["stopped"]) if "stopped" in run.fields else None
    run.ended_early = run.fields.get("ended_early", "False").lower() == "true"
    if start is None:
        return run
    start += wait

    for t, line in lines:
        if t is None or t < start or (end is not None and t > end):
            continue
        m = INTERVALS.search(line)
        if m:
            run.intervals.extend(int(us) / 1000.0 for us in m.group(1).split(",") if us)
            continue
        m = FRAME_TIMES.search(line)
        if m:
            g = m.groups()
            run.seconds.append((int(g[0]), *map(float, g[1:5]), int(g[5]), int(g[6])))
            continue
        for label, pattern, value, _, _ in COUNTERS:
            m = pattern.search(line)
            if m:
                run.values[label].append(value(m))
    run.span = sum(run.intervals) / 1000.0 if run.intervals else float(len(run.seconds))
    return run


def at(sorted_values, q):
    """The quantile as the layer's frame-times line takes it (nearest rank)."""
    return sorted_values[int(round((len(sorted_values) - 1) * q))]


def frame_stats(runs):
    """Frame-time rows of a variant: from every frame's time if logged, else from the per-second lines."""
    intervals = [ms for r in runs for ms in r.intervals]
    if intervals:
        v = sorted(intervals)
        minutes = sum(v) / 60000.0
        return {
            "frames measured": len(v),
            "minutes measured": minutes,
            "frame time median, ms": at(v, 0.5),
            "frame time mean, ms": statistics.fmean(v),
            "frame time p95, ms": at(v, 0.95),
            "frame time p99, ms": at(v, 0.99),
            "frames over 50 ms per minute": sum(1 for x in v if x > 50) / minutes if minutes else 0.0,
            "frames over 100 ms per minute": sum(1 for x in v if x > 100) / minutes if minutes else 0.0,
        }, False
    seconds = [s for r in runs for s in r.seconds]
    if not seconds:
        return {}, False
    frames = sum(s[0] for s in seconds)
    minutes = len(seconds) / 60.0

    def weighted(i):
        return sum(s[0] * s[i] for s in seconds) / frames if frames else 0.0

    return {
        "frames measured": frames,
        "minutes measured": minutes,
        "frame time median, ms": weighted(1),
        "frame time mean, ms": 60000.0 * minutes / frames if frames else 0.0,
        "frame time p95, ms": weighted(2),
        "frame time p99, ms": weighted(3),
        "frames over 50 ms per minute": sum(s[5] for s in seconds) / minutes,
        "frames over 100 ms per minute": sum(s[6] for s in seconds) / minutes,
    }, True


# Frame rows, and whether lower is better (None: not compared).
FRAME_ROWS = [
    ("frames measured", None),
    ("minutes measured", None),
    ("frame time median, ms", True),
    ("frame time mean, ms", True),
    ("frame time p95, ms", True),
    ("frame time p99, ms", True),
    ("frames over 50 ms per minute", True),
    ("frames over 100 ms per minute", True),
]


def counter_value(runs, label, how):
    """A counter over a variant's runs: each run's lines averaged (or max/min), then the runs averaged."""
    per_run = []
    for r in runs:
        v = r.values[label]
        if not v:
            continue
        per_run.append(max(v) if how == "max" else min(v) if how == "min" else statistics.fmean(v))
    if not per_run:
        return None
    return max(per_run) if how == "max" else min(per_run) if how == "min" else statistics.fmean(per_run)


def compare(base, value, better, noise):
    """The change against the first variant, in %, and a word for it."""
    if base is None or value is None:
        return ""
    if base == 0:
        return "" if value == 0 else "(new)"
    pct = 100.0 * (value - base) / abs(base)
    if abs(pct) < noise:
        return "%+.1f%% noise" % pct
    if better is None:
        return "%+.1f%%" % pct
    good = (pct < 0) == better
    return "%+.1f%% %s" % (pct, "better" if good else "WORSE")


def fmt(value):
    if value is None:
        return "-"
    if isinstance(value, int):
        return str(value)
    if abs(value) >= 1000:
        return "%.0f" % value
    if abs(value) >= 100:
        return "%.1f" % value
    return "%.2f" % value


def collect(paths):
    logs = []
    for p in map(Path, paths):
        if p.is_dir():
            logs.extend(sorted(p.glob("*.log")))
        else:
            logs.append(p)
    return logs


def summarise(paths, warmup=None, noise=5.0, out=None):
    out = out or sys.stdout
    logs = collect(paths)
    if not logs:
        print("No .log files in %s." % ", ".join(map(str, paths)), file=out)
        return 1
    runs = [read_run(p, warmup) for p in logs]
    variants = []
    for r in runs:
        if r.variant not in variants:
            variants.append(r.variant)
    by = {v: [r for r in runs if r.variant == v] for v in variants}

    print("A/B summary of %d runs: %s" % (len(runs), ", ".join(
        "%s %d" % (v, len(by[v])) for v in variants)), file=out)
    for r in runs:
        note = []
        if r.ended_early:
            note.append("ENDED EARLY (the title closed by itself)")
        if not r.intervals and not r.seconds:
            note.append("NO FRAME TIMES in the measured part")
        elif not r.intervals:
            note.append("no VICTORY_BENCHMARK frame lines: per-second figures used (~)")
        med = "median %.1f ms" % at(sorted(r.intervals), 0.5) if r.intervals else ""
        print("  %-24s %-14s %5.0f s measured %s %s" % (r.path.name, r.variant, r.span, med, "; ".join(note)), file=out)

    rows = []  # (label, [value per variant], better)
    stats = {}
    approx = False
    for v in variants:
        stats[v], a = frame_stats(by[v])
        approx = approx or a
    for label, better in FRAME_ROWS:
        rows.append((label + (" ~" if approx and label.startswith("frame time") else ""),
                     [stats[v].get(label) for v in variants], better))
    for label, _, _, how, better in COUNTERS:
        values = [counter_value(by[v], label, how) for v in variants]
        if any(x is not None for x in values):
            rows.append((label, values, better))
    # Run-to-run spread of the median: when it is wider than a difference, that difference is not to be trusted.
    spread = []
    for v in variants:
        meds = [at(sorted(r.intervals), 0.5) for r in by[v] if r.intervals]
        spread.append(100.0 * (max(meds) - min(meds)) / statistics.fmean(meds) if len(meds) > 1 else None)
    rows.append(("run-to-run spread of median, %", spread, None))

    label_w = max(len(r[0]) for r in rows) + 2
    col_w = max(12, *(len(v) + 2 for v in variants))
    cmp_w = 16
    head = "%-*s" % (label_w, "") + "%*s" % (col_w, variants[0])
    for v in variants[1:]:
        head += "%*s  %-*s" % (col_w, v, cmp_w, "vs " + variants[0])
    print("", file=out)
    print(head, file=out)
    print("-" * len(head), file=out)
    beyond = {v: [] for v in variants[1:]}
    for label, values, better in rows:
        line = "%-*s" % (label_w, label) + "%*s" % (col_w, fmt(values[0]))
        for i, v in enumerate(variants[1:], 1):
            word = "" if label.startswith(("frames measured", "minutes", "run-to-run")) else compare(
                values[0], values[i], better, noise)
            line += "%*s  %-*s" % (col_w, fmt(values[i]), cmp_w, word)
            if word.endswith(("better", "WORSE")):
                beyond[v].append("%s %s" % (label.strip(), word.split()[0] + " " + word.split()[1]))
        print(line.rstrip(), file=out)
    print("", file=out)
    print("Differences under %.0f %% are marked noise: scenes and heat differ from run to run." % noise, file=out)
    for v in variants[1:]:
        if beyond[v]:
            print("%s against %s, beyond noise: %s" % (v, variants[0], "; ".join(beyond[v])), file=out)
        else:
            print("%s against %s: nothing ranked beyond noise." % (v, variants[0]), file=out)
    return 0


def main():
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("paths", nargs="+", help="an ab-results folder, or .log files")
    parser.add_argument("--warmup", type=float, default=None,
                        help="seconds left out at the start of each run (default: the log's own, else 20)")
    parser.add_argument("--noise", type=float, default=5.0, help="differences under this %% are noise (default 5)")
    args = parser.parse_args()
    return summarise(args.paths, args.warmup, args.noise)


if __name__ == "__main__":
    sys.exit(main())
