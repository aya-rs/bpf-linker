"""Expose the Cargo package version to Bazel Rust targets."""

load("@toml2json//toml:defs.bzl", "toml")

def _cargo_toml_version_impl(rctx):
    cargo_toml = rctx.path(rctx.attr.cargo_toml)
    rctx.watch(cargo_toml)

    version = toml.decode_file(rctx, cargo_toml)["package"]["version"]
    rctx.file("BUILD.bazel", executable = False)
    rctx.file("version.bzl", "VERSION = %s\n" % json.encode(version), executable = False)

    return rctx.repo_metadata(reproducible = True)

cargo_toml_version = repository_rule(
    implementation = _cargo_toml_version_impl,
    attrs = {
        "cargo_toml": attr.label(allow_single_file = True, mandatory = True),
    },
)
