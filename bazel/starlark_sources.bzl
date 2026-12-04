"""Collect Starlark formatter inputs across Bazel package boundaries."""

_STARLARK_SOURCES = "starlark_sources"

def subpackage_labels(name):
    """Collect equally named targets from immediate child packages.

    Args:
      name: Target name in each child package.

    Returns:
      Absolute labels for the child targets.
    """
    package = native.package_name()
    prefix = "//"
    exclude = []
    if package:
        prefix = "%s%s/" % (prefix, package)
    else:
        # Bazel's globber can report the ignored bazel-<workspace> output symlink
        # as a package because its target contains the root BUILD file.
        exclude.append("bazel-*")

    children = native.subpackages(
        include = ["**"],
        exclude = exclude,
        allow_empty = True,
    )
    return [prefix + child + ":" + name for child in children]

# Parent packages use this fixed target name to collect each child.
# buildifier: disable=unnamed-macro
def starlark_sources():
    """Expose this package's Starlark files and its immediate subpackages' files."""
    native.filegroup(
        name = _STARLARK_SOURCES,
        srcs = native.glob([
            "**/*.bzl",
            "**/BUILD.bazel",
            "**/MODULE.bazel",
            "**/REPO.bazel",
        ], allow_empty = True) + subpackage_labels(_STARLARK_SOURCES),
        visibility = ["//:__subpackages__"],
    )
