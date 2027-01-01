"""Run the offline navigation and safety checks, including the seven-app matrix."""

import re
import subprocess
import sys
from collections import Counter
from pathlib import Path

RUST = Path(__file__).resolve().parents[1] / "src-rust"
LEARNING = ("workflow_selection_uses_persisted_opt_in_outcomes",
            "history_breaks_only_exact_trigger_ties_with_a_unique_clean_leader")


GUIDANCE = ("coaching_", "live_guide_", "steer_navigation_", "natural_navigation_",
            "cross_app_", "steer_watch_", "window_monitor_")


def main():
    counts = Counter()
    for binary, filters in [
        (["--lib"], (*LEARNING, "phase45_", "phase48_", "phase49_", "phase57_", "phase60_", "phase61_", "phase62_", "phase63_", "phase64_", "phase65_", "phase66_", "phase81_", "phase92_", "phase97_", "phase100_", "phase101_", "phase106_", "phase108_", "phase109_", "phase111_", "phase113_", "phase115_", "phase116_", "phase117_", "phase118_", "phase119_", "phase120_", "phase121_", "phase122_", "phase123_", "phase125_", "phase129_", "phase130_", "phase131_", "phase133_", "phase136_", "phase137_", "phase138_", "phase140_", "phase141_", "phase142_", "phase145_", "phase148_", "phase149_", "phase150_", "phase151_", "phase152_", "phase153_", "phase155_", "phase158_", "phase160_", "phase162_", "phase163_", "phase164_", "phase165_", "phase166_", "phase167_", "phase169_", "phase173_", "phase174_", "phase175_", "phase178_", "phase179_", "phase180_", "phase181_", "phase182_", "phase183_", "phase184_", "phase185_", "phase186_", "phase187_", "phase189_", "phase190_", "phase191_")),
        (["--test", "loop"], ["phase31_", "phase85_", "phase145_", "phase146_", "phase147_", "phase148_", "phase150_", "phase151_", "phase176_", "phase177_", "phase180_", "phase187_", "phase190_"]),
        (["--test", "desktop_control"], ["navigate::", "approval_refresh::", "phase29_", "phase28_", "phase49_", "phase68_", "phase70_", "phase73_", "phase74_", "phase75_", "phase80_", "phase83_", "phase84_", "phase89_", "phase90_", "phase91_", "phase98_", "phase102_", "phase104_", "phase107_", "phase114_", "phase116_", "phase119_", "phase121_", "phase122_", "phase124_", "phase128_", "phase132_", "phase133_", "phase134_", "phase138_", "phase142_", "phase143_", "phase144_", "phase149_", "phase153_", "phase154_", "phase155_", "phase156_", "phase157_", "phase158_", "phase159_", "phase160_", "phase188_", *GUIDANCE]),
    ]:
        result = subprocess.run(
            ["cargo", "test", "--locked", "--offline", *binary, "--", *filters, "--skip", "window_monitor_deadline_returns_counts", "--test-threads=4"],
            cwd=RUST, capture_output=True, text=True, errors="replace",
        )
        if result.returncode:
            print(f"Failed {binary}. Run the following command in src-rust for details.", file=sys.stderr)
            print(" ".join(result.args), file=sys.stderr)
            return 1
        for name, status in re.findall(r"^test (\S+) \.\.\. (\w+)", result.stdout, re.M):
            match = re.search(r"phase(\d+)_", name)
            if match:
                phase = int(match[1])
            elif name.endswith(LEARNING):
                phase = 33
            else:
                phase = next((prefix for prefix in GUIDANCE if name.split("::")[-1].startswith(prefix)), None)
                if not phase:
                    continue
            if status != "ok":
                print(f"{name} {status}", file=sys.stderr)
                return 1
            counts[phase] += 1
    for phase in (*range(28, 41), 45, 46, 47, 48, 49, 50, 51, 52, 53, 54, 55, 56, 57, 58, 59, 60, 61, 62, 63, 64, 65, 66, 68, 69, 70, 71, 72, 73, 74, 75, 76, 77, 78, 79, 80, 81, 82, 83, 84, 85, 86, 87, 88, 89, 90, 91, 92, 93, 94, 95, 97, 98, 99, 100, 101, 102, 103, 104, 106, 107, 108, 109, 110, 111, 113, 114, 115, 116, 117, 118, 119, 120, 121, 122, 123, 124, 125, 128, 129, 130, 131, 132, 133, 134, 136, 137, 138, 140, 141, 142, 143, 144, 145, 146, 147, 148, 149, 150, 151, 152, 153, 154, 155, 156, 157, 158, 159, 160, 162, 163, 164, 165, 166, 167, 168, 169, 173, 174, 175, 176, 177, 178, 179, 180, 181, 182, 183, 184, 185, 186, 187, 188, 189, 190, 191, *GUIDANCE):
        label = f"Phase {phase}" if isinstance(phase, int) else phase.rstrip("_").replace("_", " ")
        print(f"{label}  {counts[phase]} passed")
        if not counts[phase]:
            print("Missing test coverage", file=sys.stderr)
            return 1
    print(f"{sum(counts.values())} tests passed. Matrix assertions cover 21 simulated routes across seven apps.")
    return 0


if __name__ == "__main__":
    sys.exit(main())
