#!/usr/bin/env python3
"""Run the offline Phase 28 desktop tests and print aggregate results only."""

import re
import subprocess
import sys
import time
from collections import Counter
from pathlib import Path

RUST = Path(__file__).resolve().parents[1] / "src-rust"
GROUPS = ("find", "stop", "preview", "map")
RESULT = re.compile(r"^test (\S*phase28_\S*) \.\.\. (ok|FAILED|ignored)\b", re.MULTILINE)


def main():
    start = time.monotonic()
    try:
        run = subprocess.run(
            ["cargo", "test", "--offline", "--locked", "--test", "desktop_control", "phase28_",
             "--", "--test-threads=1"],
            cwd=RUST, capture_output=True, text=True, errors="replace",
        )
    except OSError:
        print("Could not start Cargo.", file=sys.stderr)
        return 1

    counts = {group: Counter() for group in GROUPS}
    total = Counter()
    for name, status in RESULT.findall(run.stdout):
        total[status] += 1
        for group in GROUPS:
            if f"phase28_{group}_" in name:
                counts[group][status] += 1
                break

    missing = [group for group in GROUPS if not counts[group]]
    counts["total"] = total
    for group, results in counts.items():
        size = sum(results.values())
        rate = f"{results['ok'] / size:.1%}" if size else "n/a"
        print(f"{group}: {results['ok']} passed, {results['FAILED']} failed, "
              f"{results['ignored']} ignored, pass rate {rate}")
    print(f"Cargo elapsed: {time.monotonic() - start:.2f}s")
    if missing:
        print("Missing groups: " + ", ".join(missing), file=sys.stderr)
    if run.returncode:
        print(f"Cargo exited with status {run.returncode}.", file=sys.stderr)
    return 1 if run.returncode or missing or total["FAILED"] or total["ignored"] else 0


if __name__ == "__main__":
    sys.exit(main())
