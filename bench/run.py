#!/usr/bin/env python3
"""Runs the programs of bench/ with each library, in turns, and prints a table with the median and the range.

    bench/run.py [-n RUNS] [-p PROGRAM]... NAME=DIR[,VARIABLE=VALUE]...

DIR has the programs built with one library. `make bench` gives the usual ones.
"""

import argparse
import os
import statistics
import subprocess
from pathlib import Path

PROGRAMS = sorted(path.stem for path in Path(__file__).parent.glob("*.c"))
COLUMNS = ["ms", "processor ms", "longest pause ms", "pauses ms", "peak MB", "end MB", "switches", "involuntary"]


def run(directory: str, variables: dict[str, str], program: str) -> list[float]:
    def once(*args: str) -> list[float]:
        command = [str(Path(directory) / program), *args]
        done = subprocess.run(command, env=os.environ | variables, capture_output=True, text=True, check=True, timeout=60)
        return [float(word) for word in done.stdout.split()]

    wall, processor, switches, involuntary, peak, end = once()
    longest, pauses = once("pauses")
    return [wall, processor, longest, pauses, peak / 1024, end / 1024, switches, involuntary]


def cell(values: list[float]) -> str:
    def text(value: float) -> str:
        return f"{value:.0f}" if value >= 10 or value == int(value) else f"{value:.2f}"

    return f"{text(statistics.median(values))} ({text(min(values))}-{text(max(values))})"


def main() -> None:
    parser = argparse.ArgumentParser()
    parser.add_argument("-n", type=int, default=5, help="runs of each program")
    parser.add_argument("-p", action="append", choices=PROGRAMS, help="only this program")
    parser.add_argument("library", nargs="+", metavar="NAME=DIR[,VARIABLE=VALUE]")
    args = parser.parse_args()
    libraries = {}
    for library in args.library:
        name, rest = library.split("=", 1)
        directory, *variables = rest.split(",")
        libraries[name] = (directory, dict(variable.split("=", 1) for variable in variables))
    print("| program | library | " + " | ".join(COLUMNS) + " |")
    print("|---" * (len(COLUMNS) + 2) + "|")
    for program in args.p or PROGRAMS:
        runs: dict[str, list[list[float]]] = {name: [] for name in libraries}
        for _ in range(args.n):
            for name, (directory, variables) in libraries.items():
                runs[name].append(run(directory, variables, program))
        for name, rows in runs.items():
            print(f"| {program} | {name} | " + " | ".join(cell(list(column)) for column in zip(*rows)) + " |", flush=True)


if __name__ == "__main__":
    main()
