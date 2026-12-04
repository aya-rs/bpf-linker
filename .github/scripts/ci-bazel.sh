#!/usr/bin/env bash
set -euo pipefail

os=$1
target=$2

# Downstream modules omit dev dependencies and resolve their own lockfile.
bazel query --config=ci \
  --build_metadata=COMMIT_STATUS_LABEL="Check production targets ($os, $target)" \
  --ignore_dev_dependency --lockfile_mode=off //:bpf-linker

set --
if [[ $target == riscv64gc-unknown-linux-musl ]]; then
  # QEMU requires RISC-V binaries; exclude shell and Python launchers.
  set -- --run_under=//bazel:qemu-riscv64 --test_lang_filters=rust --build_tests_only
fi

# The default JVM heap is under 2 GB on 7 GB macOS runners.
# Bazel's default test toolchain requires the execution platform to
# match the target platform constraints. Disable it because static
# musl tests can run on glibc workers, with RISC-V using QEMU.
bazel --host_jvm_args=-Xmx4g test --config=ci \
  --build_metadata=COMMIT_STATUS_LABEL="Test ($os, $target)" //... "$@" \
  --platforms="@rules_rs//rs/platforms:$target" \
  --@bazel_tools//tools/test:incompatible_use_default_test_toolchain=false
