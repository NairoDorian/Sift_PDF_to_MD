## Summary

<!-- Briefly explain **why** this change is needed and what problem it solves. -->

## Type of change

- [ ] Bug fix
- [ ] New feature
- [ ] Accuracy / pipeline improvement
- [ ] Documentation / UI polish

## Verification

- [ ] Ran `bun scripts/precommit.ts` (`cargo fmt --check`, `clippy`, unit tests, bindings check, `tsc`, `vite build`, workflow check)
- [ ] If conversion behavior changed: ran `bun scripts/precommit.ts --full` / `bash bench/golden/run.sh` (or documented the measured reason for updating the golden baseline in `docs/LEARNINGS.md`)
- [ ] If the desktop UI changed: walked the touched pages in `cd app && bun run tauri dev`

## Notes for reviewers

<!-- Mention any new dependency (with rationale in docs/DEPENDENCIES.md), thread, or setting, plus golden/benchmark results if applicable. -->
