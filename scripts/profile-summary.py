"""Aggregate recorded CPU scopes without mixing one-time and steady work."""
import json
import math
import statistics
import sys
from collections import defaultdict
from pathlib import Path


def summarize(rows):
    by_phase = defaultdict(list)
    for row in rows:
        by_phase[row["phase"]].append(row)
    summary = {}
    for phase, frames in by_phase.items():
        durations = sorted(frame["ms"] for frame in frames)
        names = {key for frame in frames for key in frame["cpu"]}
        costs = {key: statistics.mean(f["cpu"].get(key, 0) for f in frames) for key in names}
        top = sorted(costs, key=costs.get, reverse=True)
        summary[phase] = {
            "frames": len(frames),
            "mean_ms": statistics.mean(durations),
            "p95_ms": durations[math.ceil(0.95 * len(frames)) - 1],
            "peak_ms": durations[-1],
            "mean_cpu_ms": {key: costs[key] for key in top},
        }
    return summary


if __name__ == "__main__":
    path = Path(sys.argv[1])
    summary = summarize(json.loads(line) for line in path.read_text().splitlines())
    output = path.with_suffix(".summary.json")
    output.write_text(json.dumps(summary, indent=2) + "\n")
    print("Phase               Frames    Mean ms    P95 ms   Most expensive scopes (mean ms)")
    for phase, group in summary.items():
        top = list(group["mean_cpu_ms"].items())[:3]
        print(f"{phase:20} {group['frames']:5} {group['mean_ms']:10.2f} {group['p95_ms']:9.2f}   "
              + ", ".join(f"{key} {value:.2f}" for key, value in top))
    print(path, output)
