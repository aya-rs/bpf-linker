#!/usr/bin/env python3

"""Regression coverage for reading build outputs from build events."""

import importlib.util
import json
import sys
import unittest
from pathlib import Path

spec = importlib.util.spec_from_file_location(
    "bazel_build", Path(__file__).with_name("bazel-build.py")
)
assert spec is not None and spec.loader is not None
bazel_build = importlib.util.module_from_spec(spec)
sys.modules[spec.name] = bazel_build
spec.loader.exec_module(bazel_build)


def file(name: str) -> dict:
    return {"name": name, "pathPrefix": ["bazel-out", "k8-fastbuild", "bin"]}


class OutputPathsTest(unittest.TestCase):
    def test_nested_file_sets(self) -> None:
        events = [
            # Bazel announces a file set before the target that refers to it.
            {"id": {"namedSet": {"id": "1"}}, "namedSetOfFiles": {"files": [file("b")]}},
            {
                "id": {"namedSet": {"id": "0"}},
                "namedSetOfFiles": {"files": [file("a")], "fileSets": [{"id": "1"}]},
            },
            {"id": {"progress": {}}},
            {
                "id": {"targetCompleted": {"label": "//:x"}},
                "completed": {
                    "success": True,
                    "outputGroup": [
                        {"name": "default", "fileSets": [{"id": "0"}, {"id": "1"}]},
                        {"name": "other", "fileSets": [{"id": "2"}]},
                    ],
                },
            },
        ]
        self.assertEqual(
            bazel_build.output_paths(json.dumps(event) for event in events),
            ["bazel-out/k8-fastbuild/bin/a", "bazel-out/k8-fastbuild/bin/b"],
        )

    def test_no_outputs(self) -> None:
        self.assertEqual(bazel_build.output_paths([]), [])


if __name__ == "__main__":
    unittest.main()
