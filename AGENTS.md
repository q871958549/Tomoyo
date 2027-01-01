# Tomoyo contributor guide

## Start and resume
- Check the task, current branch, uncommitted files and running jobs before editing. Preserve unrelated changes. For cross-crate work read relevant design notes under docs/ and the local .agents/ADR.md if present.
- When switching tools, verify the last checkpoint against Git and test results. Reuse a running job. A previous task's approval or an old note does not authorize a new release.
- For analysis-only requests, report the evidence without editing or publishing.

## Verify
- Run `node scripts/check_hygiene.mjs` and `cargo test --workspace --quiet`. Address failures and report missing prerequisites.
- For frontend changes also run `npm --prefix frontend run test` and check the affected interface and console. For cross-crate or IPC changes, verify both sides of the contract.
- Before delivery, run the repository pre-push checks, including release readiness and Clippy. Validate the installed behavior for runtime changes. Leave existing hooks in place.

## Delivery
- For authorized routine delivery on the maintained main branch, verify the remote, tests and diff, commit only task files and push to `origin/main`. Follow any explicit review-only or no-push instruction. Never force-push.
- Version tags and GitHub releases require separate explicit confirmation. When a version bump is approved and committed to `main`, `.github/workflows/release.yml` automatically creates the remote `v<version>` tag, publishes the GitHub Release, and syncs SHA-256 manifests back to `main` after `CI` passes.
