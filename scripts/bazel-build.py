#!/usr/bin/env python3

"""Build Bazel targets and print the paths of their default outputs.

The paths come from the build's event protocol, so they name where this
build put each output, whether or not it downloaded the output. Fails if
the targets produced nothing.
"""

from __future__ import annotations

import json
import subprocess
import sys
from collections.abc import Iterable
from pathlib import Path
from tempfile import TemporaryDirectory


def output_paths(events: Iterable[str]) -> list[str]:
    """Returns the default outputs of the completed targets, in order."""
    file_sets: dict[str, dict] = {}
    pending: list[str] = []
    for line in events:
        event = json.loads(line)
        event_id = event["id"]
        if "namedSet" in event_id:
            file_sets[event_id["namedSet"]["id"]] = event["namedSetOfFiles"]
        elif "targetCompleted" in event_id:
            for group in event.get("completed", {}).get("outputGroup", []):
                if group["name"] == "default":
                    pending.extend(file_set["id"] for file_set in group.get("fileSets", []))

    paths: dict[str, None] = {}
    visited: set[str] = set()
    pending.reverse()
    while pending:
        set_id = pending.pop()
        if set_id in visited:
            continue
        visited.add(set_id)
        file_set = file_sets[set_id]
        for file in file_set.get("files", []):
            paths["/".join([*file.get("pathPrefix", []), file["name"]])] = None
        pending.extend(reversed([child["id"] for child in file_set.get("fileSets", [])]))
    return list(paths)


def build(bazel_args: list[str]) -> list[str]:
    with TemporaryDirectory() as directory:
        events = Path(directory) / "events.json"
        subprocess.run(
            ["bazel", "build", f"--build_event_json_file={events}", *bazel_args],
            check=True,
        )
        return output_paths(events.read_text().splitlines())


def main() -> None:
    paths = build(sys.argv[1:])
    if not paths:
        sys.exit("expected the targets to produce outputs")
    print(*paths, sep="\n")


if __name__ == "__main__":
    main()
