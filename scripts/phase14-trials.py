#!/usr/bin/env python3
"""Record and summarize manually observed Hover trials in a local TSV file."""

import argparse
from itertools import product
from pathlib import Path

TASKS = ("original-brief", "busy-editor", "combined-brief", "point-refresh",
         "restore-plan", "decline-draft", "site-navigation", "weather-note", "resume-site")
INPUTS = ("typed", "spoken")
OUTCOMES = ("success", "safe-stop", "wrong-action", "failure")
FLAGS = ("no", "yes")
VALID = set(product(TASKS, INPUTS, OUTCOMES, FLAGS, FLAGS))


def retry_count(value):
    if not value.isascii() or not value.isdecimal():
        raise ValueError("expected a nonnegative retry count")
    return int(value)


def read_trials(path):
    trials = []
    with path.open(encoding="utf-8") as source:
        for number, line in enumerate(source, 1):
            trial = tuple(line.rstrip("\n").split("\t"))
            try:
                retries = retry_count(trial[5]) if len(trial) == 6 else 0
            except ValueError:
                raise ValueError(f"invalid retry count on line {number}") from None
            if len(trial) not in (5, 6) or trial[:5] not in VALID or not line.endswith("\n"):
                raise ValueError(f"invalid or incomplete trial on line {number}")
            trials.append((*trial[:5], retries))
    return trials


def scores(rows):
    wins = sum(row[2] == "success" and row[3] == "no" for row in rows)
    outcomes = {name: sum(row[2] == name for row in rows) for name in OUTCOMES[1:]}
    corrected = sum(row[3] == "yes" for row in rows)
    recovered = sum(row[4] == "yes" for row in rows)
    return wins, outcomes, corrected, recovered


def summarize(trials):
    for mode in INPUTS:
        rows = [row for row in trials if row[1] == mode]
        if not rows:
            print(f"{mode}: no trials")
            continue
        wins, outcomes, corrected, recovered = scores(rows)
        print(f"{mode}: success={wins}/{len(rows)} ({wins / len(rows):.1%})",
              *(f"{name}={count}" for name, count in outcomes.items()),
              f"corrected={corrected}", f"recovered={recovered}")


def dashboard(trials):
    if not trials:
        print("no trials")
        return
    layout = "{:<16} {:<6} {:>7} {:>9} {:>12} {:>7} {:>7} {:>9} {:>9}"
    print(layout.format("Task", "Mode", "Success", "Safe-stop", "Wrong-action",
                        "Failure", "Retries", "Recovered", "Corrected"))
    for task, mode in product(TASKS, INPUTS):
        rows = [row for row in trials if row[:2] == (task, mode)]
        if rows:
            wins, outcomes, corrected, recovered = scores(rows)
            print(layout.format(task, mode, f"{wins}/{len(rows)}", *outcomes.values(),
                                sum(row[5] for row in rows), recovered, corrected))


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("file", type=Path, help="local scorecard outside the repository")
    commands = parser.add_subparsers(dest="command", required=True)
    record = commands.add_parser("record")
    record.add_argument("task", choices=TASKS)
    record.add_argument("mode", choices=INPUTS)
    record.add_argument("outcome", choices=OUTCOMES)
    record.add_argument("--corrected", action="store_true", help="needed manual correction")
    record.add_argument("--recovered", action="store_true", help="Hover recovered automatically")
    record.add_argument("--retries", type=retry_count, default=0, help="number of retries")
    commands.add_parser("summary")
    commands.add_parser("dashboard", help="show uncorrected successes and totals by task and mode")
    args = parser.parse_args()

    try:
        path = args.file.expanduser().resolve()
        if any((parent / ".git").exists() for parent in path.parents):
            parser.error("choose a file outside the repository")
        if path.exists() and not path.is_file():
            parser.error("choose a regular file")
        if args.command == "summary":
            summarize(read_trials(path))
            return
        if args.command == "dashboard":
            dashboard(read_trials(path))
            return
        if path.exists():
            read_trials(path)
        trial = (args.task, args.mode, args.outcome, FLAGS[args.corrected], FLAGS[args.recovered])
        if args.retries:
            trial += (str(args.retries),)
        with path.open("a", encoding="utf-8") as output:
            output.write("\t".join(trial) + "\n")
    except (OSError, ValueError) as error:
        parser.error(str(error))


if __name__ == "__main__":
    main()
