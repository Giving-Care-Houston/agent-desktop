# Change proofs

A change proof is a real-app run of the same leg on the base and head commits. It is not a unit test and it never trusts the command's own `ok` field. The leg's harness reads an independent oracle, and the runner records both runs.

## Contract

`proofs/legs.json` is the reviewed inventory. A leg names:

- `id`: the stable proof id.
- `platform`: `macos`, `linux`, or `windows`.
- `command`: the harness command to run inside each worktree.
- `expect`: what the base and head runs must be (`same`, `pass`, or `fail`).
- `maps`: the source globs that require this leg.
- `report_glob`: optional JSON evidence to copy from the harness suite.

The platform-specific part is only the command. The runner and validator are platform-independent.

## Run a proof

A proof runs commits, not the working tree. Commit the change first.

```sh
python3 scripts/proof_change.py run --leg linux.ref_actions.scroll_headless_refusal \
  --base origin/main --head HEAD --base-expect fail --head-expect pass
```

The runner creates detached base and head worktrees, runs the leg in each, and writes:

```text
proof/<leg>/
  summary.json
  base/stdout.txt
  base/stderr.txt
  base/reports/
  head/stdout.txt
  head/stderr.txt
  head/reports/
```

`summary.json` records the leg, platform, both commits, both statuses, durations, file hashes, and whether the run was marked trusted.

## Check what a change requires

```sh
python3 scripts/proof_change.py check --base origin/main --head HEAD
```

The check maps changed files to legs and fails when a required proof is missing, stale, blocked, or does not have the expected base/head result.

## Trust model

A local proof is feedback for the agent. It is not merge evidence: an agent can write or alter local files. Merge evidence is a proof produced by the trusted CI runner and checked in the same job with `--trusted`, where the workflow sets `AGENT_DESKTOP_PROOF_TRUSTED=1`.

The runner never trusts a leg's exit status alone as an oracle. It records the harness run and copies the harness's evidence reports. The leg manifest and harness are reviewed code; a new leg or oracle is a review decision.

A trusted proof cannot cover a mapped change that also edits the harness, a fixture, an oracle or the proof gate. Merge that infrastructure change separately, then prove the product change against the new base.

## The rules a proof enforces

- `fix`: base fails, head passes.
- `feat`: base fails or refuses, head passes.
- `refactor`: base and head are both `pass`.

`check` derives the required expectation from the PR title (or the head commit subject when no title is supplied). A `fix:` or `feat:` requires `base=fail, head=pass`; a `refactor:` or `perf:` requires `base=same, head=same`. Pass the matching `--base-expect` and `--head-expect` to `run`; a summary with the wrong expectation is rejected.
- A blocked prerequisite is not a proof.
- A stale commit is not a proof.
- A retry is not recorded as a pass; the leg must pass on the first run.

The first slice uses the existing Linux native harness and the full macOS and Windows harnesses. Add narrower legs as the harnesses grow a selector; do not add a second harness.

The map is a ratchet. A path with no leg is not covered yet; add a leg before relying on it. `proof-linux.yml` is the only PR adapter, and it is opt-in with the repository variable `LINUX_E2E_RUNNER`; until it is set the job is skipped rather than red. macOS and Windows proofs are manual on a disposable or exclusive machine:

```sh
python3 scripts/proof_change.py run --leg macos.native.full --base origin/main --head HEAD
python3 scripts/proof_change.py run --leg windows.native.full --base origin/main --head HEAD
```

Do not run a `pull_request` job on a self-hosted macOS runner. A PR can execute untrusted code there; the macOS proof is manual until a disposable runner exists.

## Workflow

```sh
python3 scripts/proof_change.py required --platform linux --base origin/main --head HEAD
python3 scripts/proof_change.py run --leg linux.ref_actions.scroll_headless_refusal --base origin/main --head HEAD --base-expect fail --head-expect pass
python3 scripts/proof_change.py check --platform linux --base origin/main --head HEAD --trusted
```

`required` prints only the legs for the requested platform. A platform job cannot fail on another platform's leg.
