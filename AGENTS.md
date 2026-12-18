# ha-apps

Home Assistant app repository: every directory with a `config.yaml` is one app. The Supervisor builds its `Dockerfile` on the device. App-specific notes are in `<app>/AGENTS.md`.

## Language

Everything in this repository is written in English: README.md, AGENTS.md, code comments, `config.yaml` descriptions, log and error messages, commit and PR messages. German that is functional stays German, never translate it:

- the German UI translations (listyeet: `T.de` in `src/index.html`, `translations/de.yaml`)
- German words the code matches (unit words like `gramm|stück` in the amount regex in `listyeet/src/amount.rs`)
- German test and example data (`Kühlregal`, `Rispentomaten`, …)

## Git workflow

Same as in `../homelab`:

- Never work directly on `main`. Every change gets its own worktree under `.worktrees/` (gitignored) on a new branch from `main`: `git worktree add .worktrees/<feature> -b <feature> origin/main`.
- Commit every change right away in the worktree. Push the branch (`git push -u origin <feature>`) and open a PR against `main` right away (`gh pr create --base main`); later commits go to the same branch.
- After the merge: `git worktree remove .worktrees/<feature>`, `git branch -d <feature>`, and `git pull` in the main checkout.

## Release

HA only offers an update when `version` in `<app>/config.yaml` changes. Every change meant for the device bumps the version in the same commit.

- So far: patch for every change (including `feat`), minor for bigger new features (e.g. 0.2.0 subcategories, 0.3.0 import/export and merging).
- **listyeet**: the version is in three places; bump all of them to the same value: `listyeet/config.yaml`, `listyeet/Cargo.toml` and the `name = "listyeet"` entry in `listyeet/Cargo.lock`. The `Dockerfile` builds with `--locked`, so a stale `Cargo.lock` breaks the build on the device. `cargo test --locked` checks this locally.
- User-visible behavior goes into the app's `README.md`.
- Commit: Conventional Commits with the app as scope, bullet points in the body, the last bullet is the version:

  ```
  feat(listyeet): input bar for new todos

  - …
  - Version 0.3.6
  ```

- After the PR is merged: in HA, App Store → ⋮ → Check for updates → Update. The build on the device takes a few minutes.
