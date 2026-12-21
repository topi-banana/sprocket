# GitHub dependency updates

Dependabot does not support Sprocket's `Sprocket.toml` ecosystem. To detect
dependency updates on GitHub, use the reusable workflow shipped in this
repository. It runs `sprocket outdated` against the dependencies declared in
`Sprocket.toml`, using the repositories configured for the workspace, and
maintains a single open issue titled "Dependency updates available" listing any
newer Maven releases.

## Setup

Add a workflow that runs on a daily schedule (and manually on demand) to your
Sprocket project:

```yaml
# .github/workflows/dependency-updates.yml
name: Dependency updates

on:
  schedule:
    # Daily at 03:17 UTC
    - cron: "17 3 * * *"
  workflow_dispatch:

permissions: {}

jobs:
  dependencies:
    permissions:
      contents: read
      issues: write
    uses: topi-banana/sprocket/.github/workflows/dependency-updates.yml@main
```

The reusable workflow checks out the project on the default branch, builds
Sprocket, runs `sprocket outdated --format json`, and updates the tracking issue.
When no updates remain, it closes the issue. No Rust setup is required in the
calling workflow.

### Options

Pass inputs to the reusable workflow with `with:`:

```yaml
jobs:
  dependencies:
    uses: topi-banana/sprocket/.github/workflows/dependency-updates.yml@main
    with:
      manifest-path: app/Sprocket.toml
      sprocket-ref: main
```

- `manifest-path`: Path to `Sprocket.toml`. Defaults to the workspace root
  discovered from the repository root.
- `sprocket-repository`: Repository containing Sprocket. Defaults to
  `topi-banana/sprocket`.
- `sprocket-ref`: Git ref of Sprocket to build. Defaults to `main`.

## Local usage

The same detection is available directly from the CLI:

```console
$ sprocket outdated
Dependency                     Current      Latest       Requirement    Manifest
-----------------------------  -----------  -----------  -------------  ---------------------
com.google.guava:guava         33.4.0-jre   33.5.0-jre   33.4.0-jre     Sprocket.toml

$ sprocket outdated --format json
$ sprocket outdated --exit-code
```

`sprocket outdated` examines direct dependencies in `dependencies`,
`dev-dependencies`, `build-dependencies`, and `annotation-processors` for the
selected workspace members. Fixed requirements are compared with the latest
release published in the configured Maven repositories. Dynamic requirements
(`1.+`, ranges, `latest.release`, ...) use the version pinned in `Sprocket.lock`
when present. Workspace selection flags such as `-p/--package` and `--workspace`
are supported.

With `--exit-code`, the command exits with status `1` when at least one update
is available and `0` otherwise, which is useful in other CI checks.
