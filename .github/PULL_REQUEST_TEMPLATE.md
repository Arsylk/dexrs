## Summary

<!-- What does this PR change and why? Link the relevant section in docs/ if applicable. -->

## Checklist

- [ ] No `unsafe` code introduced (`#![forbid(unsafe_code)]`)
- [ ] No panics / unchecked indexing on untrusted input; bounded by `Fuel`
- [ ] Positive and negative tests added for every new rule or bug fix
- [ ] `scripts/check.sh` passes cleanly (`fmt`, `clippy -D warnings`, tests, `doc`, plugin neutrality)
- [ ] Relevant contract docs under `docs/` updated (if public API or behavior changed)
