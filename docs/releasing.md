# Releasing

Update the Cargo workspace version, lockfile, npm source version, and changelog in one pull request.
The docs changelog page is generated from `CHANGELOG.md`: run `node scripts/sync-docs-changelog.js` and commit
`apps/docs/content/docs/changelog.mdx` in the same pull request.
The `Release docs changelog` CI job runs only when the workspace version changes, and the pre-commit hook runs the same
check, so the page cannot fall behind a release.
After it merges to `main`, changes to `Cargo.toml` trigger the existing Release workflow.
An unchanged published version skips publication. Manual dispatch remains available for retries.

The workflow builds and checks the native CLI and FFI archives, bundles the CLI executables into npm,
publishes npm through trusted publishing (OIDC), and publishes GitHub archives, checksums, and provenance
with the built-in `GITHUB_TOKEN`. No extra release token or package-update commit is required.
The npm job runs in the `Release` environment, so a reviewer approves it in the workflow run before it publishes.

The Homebrew formula lives in `Homebrew/homebrew-core` and builds from the release tag's source archive.
Homebrew's autobump automation detects the new tag and updates the formula, so the release needs no Homebrew step.
Homebrew availability can lag behind npm and GitHub publication.
There is no official Scoop package; do not advertise Scoop installation until `ScoopInstaller/Main` accepts one.
