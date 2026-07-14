# Packaging pipeline

The checked-in manifests are complete release templates. The release workflow
replaces `__REPOSITORY__` and the platform SHA-256 placeholders with the tag's
actual repository and archive digests before publishing them. Linux `.deb`,
`.rpm`, and `.pkg.tar.zst` packages are produced from `nfpm.yaml`; the same
three versioned executables are present in every archive and package.

## Public release gate

A formal release must not publish source alone. Each supported platform archive
must contain the three executables, README, both licenses, and generated
third-party notices. The release must also publish:

```text
SHA256SUMS
SHA256SUMS.sig
codex-log-doctor-v1.0.0-sbom.cdx.json
codex-log-doctor-v1.0.0-provenance.intoto.jsonl
verification-v1.0.0.json
verification-v1.0.0.md
THIRD_PARTY_LICENSES.txt
```

The current local snapshot does not yet have a signature, SBOM, provenance,
third-party notice bundle, public tag, or release URL. The checked-in release
workflow is therefore not evidence that those assets have actually been
produced. Its `preflight` job intentionally refuses publication while the
structured evidence fields are null or `THIRD_PARTY_LICENSES.txt` is missing.
Release qualification must close every gap recorded in
`docs/verification/v1.0.0.md` before a tag is published.

The recommended GitHub social preview is available at
`docs/assets/social-preview.png` with an editable SVG source beside it.
