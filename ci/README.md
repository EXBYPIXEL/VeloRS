# CI

`ci.yml` is the GitHub Actions workflow (fmt, clippy `-D warnings`, test).

The automation token used to push this branch lacks the `workflow` scope, so it
cannot place files under `.github/workflows/`. To enable CI, move it manually:

```sh
git mv ci/ci.yml .github/workflows/ci.yml && git commit -m "Enable CI workflow"
```
