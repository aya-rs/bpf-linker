"""Bazel release archive definition for bpf-linker."""

load("@bazel_lib//lib:copy_file.bzl", "copy_file")
load("@bazel_lib//lib:transitions.bzl", "platform_transition_filegroup")
load("@tar.bzl", "tar")
load("@with_cfg.bzl", "with_cfg")

def _release_filegroup(features, settings = {}):
    """Builds a platform_transition_filegroup that applies release settings.

    Args:
        features: C++ toolchain features to enable.
        settings: Additional settings for the target operating system.

    Returns:
        The rule and with_cfg's internal rule; export both.
    """
    builder = with_cfg(platform_transition_filegroup)
    builder.set("compilation_mode", "opt")
    builder.extend("copt", ["-g"])
    builder.extend("features", features)
    builder.set("strip", "never")
    builder.set(Label("@rules_rust//rust/settings:codegen_units"), 1)
    builder.extend(Label("@rules_rust//rust/settings:extra_rustc_flag"), [
        "-Cdebuginfo=2",
        "-Cdwarf-version=5",
        "-Cstrip=none",
    ])

    # Linux --fission=opt still splits Rust and C/C++ debug information in the
    # C/C++ ThinLTO backend and packages the resulting .dwo files into .dwp.
    # Disable only rustc's own .dwo generation: rules_rust requires nightly-only
    # -Zsplit-dwarf-out-dir, but the Bazel toolchain uses stable Rust.
    # https://github.com/bazelbuild/rules_rust/pull/4186
    builder.set(Label("@rules_rust//rust/settings:skip_fission_for_rust"), True)
    for setting, value in settings.items():
        builder.set(setting, value)
    return builder.build()

# https://bazel.build/reference/command-line-reference#flag--fission
release_linux_filegroup, _release_linux_filegroup_internal = _release_filegroup(
    ["thin_lto"],
    {"fission": ["opt"]},
)

# The prebuilt LLVM toolchain has no PowerPC backend, so build the compiler
# from source.
_POWERPC_SETTINGS = {Label("@llvm//toolchain:bootstrap_stage"): "stage1_from_source"}

release_linux_powerpc_filegroup, _release_linux_powerpc_filegroup_internal = _release_filegroup(
    ["thin_lto"],
    {"fission": ["opt"]} | _POWERPC_SETTINGS,
)

# https://bazel.build/reference/command-line-reference#flag--apple_generate_dsym
release_macos_filegroup, _release_macos_filegroup_internal = _release_filegroup(
    ["thin_lto"],
    {"apple_generate_dsym": True},
)

# https://bazel.build/reference/command-line-reference#flag--features
# rules_cc checks generate_pdb_file before declaring the PDB output:
# https://github.com/bazelbuild/rules_cc/blob/0.2.19/cc/private/rules_impl/cc_binary_impl.bzl#L611-L616
release_windows_filegroup, _release_windows_filegroup_internal = _release_filegroup(
    ["thin_lto", "generate_pdb_file"],
)

# Linkers using an older LLVM need native objects, not newer bitcode, so LLVM
# archives for Cargo builds skip ThinLTO.
release_llvm_archive_filegroup, _release_llvm_archive_filegroup_internal = _release_filegroup([])

release_llvm_archive_powerpc_filegroup, _release_llvm_archive_powerpc_filegroup_internal = _release_filegroup(
    [],
    _POWERPC_SETTINGS,
)

def bpf_linker_release(name, binary):
    """Archives the binary and debug information as separate zstd archives.

    Args:
        name: Name of the release archive target.
        binary: Binary target supplying the executable and debug output groups.
    """
    debug_info = name + "_debug_info"

    native.filegroup(
        name = debug_info,
        srcs = [binary],
        # rules_rust creates these output groups:
        # dwp_file: https://github.com/hermeticbuild/rules_rust/blob/8a2219c1fcf2070120c26dc67eb8aeacfc5a3819/rust/private/rustc.bzl#L2083-L2104
        # dsym_folder: https://github.com/hermeticbuild/rules_rust/blob/8a2219c1fcf2070120c26dc67eb8aeacfc5a3819/rust/private/rustc.bzl#L1901-L1909
        # pdb_file: https://github.com/hermeticbuild/rules_rust/blob/8a2219c1fcf2070120c26dc67eb8aeacfc5a3819/rust/private/rustc.bzl#L2059-L2062
        output_group = select({
            "@platforms//os:linux": "dwp_file",
            "@platforms//os:macos": "dsym_folder",
            "@platforms//os:windows": "pdb_file",
        }),
        tags = ["manual"],
    )

    tar(
        name = name,
        srcs = [binary],
        args = [
            "--options",
            "zstd:compression-level=22",  # Max compression.
        ],
        compress = "zstd",
        include_runfiles = False,
        tags = ["manual"],
    )

    tar(
        name = name + "-debuginfo",
        srcs = [debug_info],
        args = [
            "--options",
            "zstd:compression-level=22",  # Max compression.
        ],
        compress = "zstd",
        tags = ["manual"],
    )

def release_archive_for_platform(name, archive, release_filegroup, target_platform, **kwargs):
    """Builds an archive for a target platform and names it `<name>.tar.zst`.

    Args:
        name: Name of the target and basename of the archive.
        archive: Archive target to build for the platform.
        release_filegroup: Release filegroup rule to build it with.
        target_platform: Platform to build the archive for.
        **kwargs: Common attributes, such as `testonly`, for both targets.
    """
    transitioned = name + "-transitioned"
    release_filegroup(
        name = transitioned,
        srcs = [archive],
        tags = ["manual"],
        target_platform = target_platform,
        **kwargs,
    )
    copy_file(
        name = name,
        src = transitioned,
        out = name + ".tar.zst",
        allow_symlink = True,
        tags = ["manual"],
        **kwargs,
    )
