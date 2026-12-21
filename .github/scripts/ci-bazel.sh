#!/usr/bin/env bash
set -euo pipefail

# Startup options may precede the Bazel command.
for arg in "$@"; do
  case "$arg" in
    query)
      # Downstream modules omit dev dependencies and resolve their own lockfile.
      exec bazel "$@" --ignore_dev_dependency --lockfile_mode=off //:bpf-linker
      ;;
    test)
      # Static musl tests run on glibc workers, with other architectures using
      # QEMU.
      # The default test toolchain requires matching platform constraints.
      exec bazel "$@" --@bazel_tools//tools/test:incompatible_use_default_test_toolchain=false //...
      ;;
  esac
done

echo "expected a Bazel query or test command" >&2
exit 2
