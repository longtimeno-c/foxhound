"""What the title reads from its files, from a log of VICTORY_DSTORAGE_LOG=<file>.

  python -I scripts/dstorage-reads.py <log> [seconds from] [seconds to]

Gives, for each file: reads, MB, the share under 28 KiB, the mean time of a read,
bytes read more than once. And what VICTORY_DSTORAGE_JOIN_KB could join: reads
that were waiting when another within 128 KiB of the same file started. The log
names files and places in them only; keep it out of the repository all the same.
"""
import sys
from bisect import bisect_left, insort
from collections import defaultdict

SMALL = 28 << 10
WITHIN = 128 << 10
MEMORY_SOURCE = 1 << 22


def parse(lines):
    """The reads of files: (file, offset, bytes, submitted, started, done), by start."""
    names, reads = {}, []
    for line in lines:
        f = line.rstrip("\n").split("\t")
        if f[0] == "F" and len(f) >= 3:
            names[f[1]] = f[2]
        elif f[0] == "R" and len(f) >= 13:
            offset, size, options = int(f[4]), int(f[5]), int(f[7], 16)
            if not options & MEMORY_SOURCE and size:
                reads.append((names.get(f[3], f[3]), offset, size, int(f[9]), int(f[10]), int(f[11])))
    reads.sort(key=lambda r: r[4])
    return reads


def joinable(reads):
    """Reads that waited while another within WITHIN of their file started."""
    by_file = defaultdict(list)
    for at, r in enumerate(reads):
        by_file[r[0]].append((r[3], at))
    joined = set()
    for waiting in by_file.values():
        waiting.sort()
        near, next_one = [], 0  # submitted, not started: (offset, number)
        for at in sorted(at for _, at in waiting):
            _, offset, size, _, started, _ = reads[at]
            while next_one < len(waiting) and waiting[next_one][0] <= started:
                other = waiting[next_one][1]
                if other not in joined and other >= at:
                    insort(near, (reads[other][1], other))
                next_one += 1
            if at in joined:
                continue
            here = bisect_left(near, (offset, at))
            if here < len(near) and near[here] == (offset, at):
                near.pop(here)
            low = bisect_left(near, (offset + size - WITHIN, -1))
            while low < len(near) and near[low][0] < offset + WITHIN:
                other = near[low][1]
                if reads[other][1] + reads[other][2] - offset <= WITHIN:
                    joined.add(other)
                    near.pop(low)
                else:
                    low += 1
    return joined


def main():
    if len(sys.argv) < 2:
        sys.exit(__doc__)
    with open(sys.argv[1], encoding="utf-8", errors="replace") as log:
        reads = parse(log)
    if not reads:
        sys.exit("no reads of files in this log")
    begin = reads[0][4]
    low = float(sys.argv[2]) if len(sys.argv) > 2 else 0
    high = float(sys.argv[3]) if len(sys.argv) > 3 else float("inf")
    reads = [r for r in reads if low <= (r[4] - begin) / 1e3 <= high]
    joined = joinable(reads)
    rows = defaultdict(lambda: [0, 0, 0, 0, 0, 0])
    seen = set()
    for at, (name, offset, size, _, started, done) in enumerate(reads):
        again = (name, offset, size) in seen
        seen.add((name, offset, size))
        for key in (name, "all"):
            row = rows[key]
            row[0] += 1
            row[1] += size
            row[2] += size < SMALL
            row[3] += done - started
            row[4] += size if again else 0
            row[5] += at in joined
    print(f"{'file':40} {'reads':>8} {'MB':>8} {'<28 KiB':>8} {'ms each':>8} {'MB again':>9} {'joinable':>9}")
    for name, (n, size, small, ms, again, join) in sorted(rows.items(), key=lambda r: -r[1][1]):
        print(f"{name[-40:]:40} {n:8} {size / 1e6:8.1f} {small / n:8.0%} {ms / n:8.1f} {again / 1e6:9.1f} {join / n:9.0%}")


if __name__ == "__main__":
    main()
