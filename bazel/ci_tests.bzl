"""Define CI test variants for the Linux target platforms."""

load("@bazel_lib//lib:transitions.bzl", "platform_transition_filegroup", "platform_transition_test")
load("//bazel:starlark_sources.bzl", "subpackage_labels")

def _ci_tests_impl(name, visibility, children):
    remote_only = select({
        "//bazel/toolchains:linux_rbe_aarch64": [],
        "//bazel/toolchains:linux_rbe_x86_64": [],
        "//conditions:default": ["@platforms//:incompatible"],
    })

    # Native musl tests run directly on the executors, so they must match
    # the executors' architecture.
    native_musl = {
        "%s-musl" % cpu: struct(
            platform = "@rules_rs//rs/platforms:%s-unknown-linux-musl" % cpu,
            compatible_with = select({
                "//bazel/toolchains:linux_rbe_" + cpu: [],
                "//conditions:default": ["@platforms//:incompatible"],
            }),
        )
        for cpu in ["aarch64", "x86_64"]
    }
    tests = list(children)
    build_targets = [child + "-build" for child in children]
    for target_name, target in native.existing_rules().items():
        kind = target["kind"]
        tags = target["tags"]
        if kind == "test_suite" or "manual" in tags:
            continue
        if not kind.endswith("_test"):
            build_targets.append(":" + target_name)
            continue
        platforms = dict(native_musl)
        if kind == "rust_test":
            platforms["powerpc64-musl"] = struct(
                platform = "//platforms:ci_powerpc64_musl",
                compatible_with = remote_only,
            )
            platforms["powerpc64le-musl"] = struct(
                platform = "//platforms:ci_powerpc64le_musl",
                compatible_with = remote_only,
            )
            platforms["riscv64-musl"] = struct(
                platform = "//platforms:ci_riscv64_musl",
                compatible_with = remote_only,
            )
        size = target["size"]
        for suffix, variant_platform in platforms.items():
            variant = "%s-%s-%s" % (name, suffix, target_name)
            platform_transition_test(
                name = variant,
                binary = ":" + target_name,
                size = size,
                target_compatible_with = variant_platform.compatible_with,
                target_platform = variant_platform.platform,
                tags = tags,
            )
            tests.append(variant)
    native.test_suite(
        name = name,
        tests = tests,
        visibility = visibility,
    )

    native.filegroup(
        name = name + "-build",
        srcs = build_targets,
        testonly = True,
        visibility = visibility,
    )

    if not native.package_name():
        platform_transition_filegroup(
            name = name + "-musl-build",
            srcs = [":" + name + "-build"],
            target_compatible_with = remote_only,
            target_platform = "@rules_rs//rs/platforms:x86_64-unknown-linux-musl",
            testonly = True,
        )

_ci_tests = macro(
    implementation = _ci_tests_impl,
    attrs = {"children": attr.string_list(configurable = False, mandatory = True)},
    finalizer = True,
)

def ci_tests(name, visibility):
    """Register platform variants and collect them across child packages.

    Args:
      name: CI suite name shared by all packages.
      visibility: Packages that can consume the suite and build targets.
    """
    _ci_tests(name = name, visibility = visibility, children = subpackage_labels(name))
