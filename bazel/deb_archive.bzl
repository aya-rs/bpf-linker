"""Repository rule for files from a Debian binary package."""

def _deb_archive_impl(rctx):
    # A .deb is an ar archive; Bazel extracts its members but not data.tar.
    rctx.download_and_extract(
        integrity = rctx.attr.integrity,
        type = "deb",
        url = rctx.attr.urls,
    )
    data = [f for f in rctx.path(".").readdir() if f.basename.startswith("data.tar.")]
    if len(data) != 1:
        fail("expected one data.tar.* in the package, found %s" % data)
    rctx.extract(data[0])
    for f in rctx.path(".").readdir():
        if f.basename in ("control.tar.xz", "control.tar.zst", "debian-binary") or f == data[0]:
            rctx.delete(f)
    rctx.file("BUILD.bazel", rctx.attr.build_file_content)

deb_archive = repository_rule(
    implementation = _deb_archive_impl,
    attrs = {
        "build_file_content": attr.string(mandatory = True),
        "integrity": attr.string(mandatory = True),
        "urls": attr.string_list(mandatory = True),
    },
    doc = "Extracts the data archive of a Debian binary package.",
)
