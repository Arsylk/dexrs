## Summary

<!-- What does this PR change and why? Link the relevant section in docs/ if applicable. -->

## Checklist

- [ ] No `unsafe` code introduced (`#![forbid(unsafe_code)]`)
- [ ] No panics / unchecked indexing on untrusted input; bounded by `Fuel`
- [ ] Positive and negative tests added for every new rule or bug fix
- [ ] `scripts/check.sh` passes cleanly (`fmt`, `clippy -D warnings`, tests, `doc`, plugin neutrality)
- [ ] Relevant `.md` docs (`README.md` and `docs/*.md`) updated before commit so documentation stays in sync with code
