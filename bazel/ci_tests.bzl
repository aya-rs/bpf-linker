"""Define CI test variants for the Linux target platforms."""

load("@bazel_lib//lib:transitions.bzl", "platform_transition_test")

def _ci_tests_impl(name, visibility):
    tests = []
    build_targets = []
    for target in native.existing_rules().values():
        kind = target["kind"]
        if kind == "test_suite" or "manual" in target["tags"]:
            continue
        if not kind.endswith("_test"):
            build_targets.append(":" + target["name"])
            continue
        platforms = {"x86_64-musl": "@rules_rs//rs/platforms:x86_64-unknown-linux-musl"}
        if kind == "rust_test":
            platforms["riscv64-musl"] = "//platforms:ci_riscv64_musl"
        for suffix, platform in platforms.items():
            variant = "%s-%s-%s" % (name, suffix, target["name"])
            platform_transition_test(
                name = variant,
                binary = ":" + target["name"],
                size = target["size"],
                target_platform = platform,
                tags = list(target["tags"]) + ["manual"],
            )
            tests.append(variant)
    native.test_suite(
        name = name,
        tests = tests,
        visibility = visibility,
        tags = ["manual"],
    )

    native.filegroup(
        name = name + "-build",
        srcs = build_targets,
        tags = ["manual"],
        testonly = True,
        visibility = visibility,
    )

ci_tests = macro(implementation = _ci_tests_impl, finalizer = True)
