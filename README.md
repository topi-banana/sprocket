# Sprocket

Sprocket is a Cargo-style package manager and build tool for Java. Projects are
described by a `Sprocket.toml` manifest and locked with a `Sprocket.lock` file,
just like Cargo. Dependencies are resolved from Maven repositories (Maven
Central by default), and compilation uses the built-in `sprocket-javac`
compiler for its supported subset, falling back to the native `javac` tool
from the JDK for unsupported Java features.

```console
$ sprocket new hello
$ cd hello
$ sprocket run
   Compiling hello v0.1.0 (/path/to/hello)
    Finished `dev` profile [unoptimized + debuginfo] target(s) in 0.42s
     Running `java -cp target/debug/classes hello.Main`
Hello, world!
```

## Commands

| Command | Description |
| --- | --- |
| `sprocket new <path>` | Create a new application (or `--lib`) package |
| `sprocket init [path]` | Create a package in an existing directory |
| `sprocket add <group:artifact[@version]>` | Add Maven dependencies to `Sprocket.toml` |
| `sprocket build [--release]` | Resolve dependencies and compile with `javac`, then package a jar |
| `sprocket check [--release]` | Compile without packaging the jar |
| `sprocket typecheck [PATHS...]` | Type-check Java sources with the built-in type inference engine |
| `sprocket fmt [--check] [--indent-width N] [--tabs] [PATHS...]` | Format Java sources with the built-in formatter |
| `sprocket lint [PATHS...]` | Lint Java sources and report type diagnostics |
| `sprocket lsp [--stdio]` | Run the built-in language server on stdin/stdout |
| `sprocket run [--release] [--bin <name>] [-- <args>]` | Build and run the main class with `java` |
| `sprocket test [--release] [--no-run] [FILTER]` | Compile and run JUnit 4 / JUnit 5 tests |
| `sprocket clean` | Remove `target/` |
| `sprocket update` | Re-resolve dynamic version requirements and update the lock file |
| `sprocket outdated` | Check for newer versions of dependencies declared in `Sprocket.toml` |
| `sprocket metadata` | Print the resolved dependency graph as Cargo-like JSON |
| `sprocket jdk install <version>` | Download a Temurin JDK into `~/.sprocket/jdk/<version>` |
| `sprocket jdk list` | List installed JDKs |
| `sprocket jdk default <version>` | Set the JDK used by Sprocket |
| `sprocket jdk current` | Show the active JDK |
| `sprocket jdk uninstall <version>` | Remove an installed JDK |

Workspace-aware commands accept Cargo's selection flags: `-p/--package <SPEC>`
and `--workspace` (alias `--all`). Build commands (`build`, `check`, `test`,
`run`, and `metadata`) accept Cargo's feature flags: `--features <FEATURES>`
(space or comma separated, repeatable), `--all-features`, and
`--no-default-features`. Global flags mirror Cargo: `-q/--quiet`, `-v/--verbose`,
`--color`, `--manifest-path`, `--target-dir`, `--offline`, `--locked`, and
`--frozen`.
Downloads and dependency resolution display `indicatif` progress bars on a
terminal. Status lines use Cargo's right-aligned layout and colors.

## Built-in analysis and compiler crates

The workspace includes six `no_std` (`alloc`-only) crates that share the same
lossless Java concrete syntax tree:

- `sprocket-cst` — lossless CST and typed AST wrappers generated at build time
  from `crates/cst/java.ungram` using the `ungrammar` crate. The grammar file is
  the single source of truth for syntax node and token kinds used by every
  other crate.
- `sprocket-types` — minimal Java type inference and type checking.
- `sprocket-formatter` — minimal formatter with `indent_width` and `use_tabs`
  configuration (`sprocket fmt --indent-width`, `--tabs`, `--check`).
- `sprocket-linter` — minimal linter with `unused-variables`, `empty-block`,
  `naming`, type-error, and `nullability` rules, individually configurable from
  `sprocket lint`, `LinterConfig`, and project lint configuration files.
- `sprocket-lsp` — minimal JSON-RPC/LSP server with document synchronization,
  publish diagnostics, formatting, hover, and keyword completion. Configuration
  is `LspConfig { formatter, linter }`.
- `sprocket-javac` — `no_std` Java compiler emitting JVM class files. For the
  supported subset (classes, fields, constructors, methods, control flow,
  arrays, inheritance, constants, arithmetic, strings, and basic calls), its
  output is tested byte-for-byte against OpenJDK `javac`, including `-g`,
  `-parameters`, and `--release` variants. `sprocket build`/`check` use this
  crate first and fall back to the native JDK `javac` for constructs outside
  the built-in subset (for example annotation processing, generics, lambdas,
  enums, or try/catch).

The `javac` parity tests live in `crates/javac/tests/parity.rs` and invoke the
JDK `javac` found via `SPROCKET_JAVAC`, `JAVA_HOME`, or `~/.sprocket/jdk/`.
Byte-for-byte parity requires JDK 21 or newer; the tests use the installed
JDK's class-file version and skip when `javac` is unavailable or too old.

### Linter configuration

Lint levels and rule-specific options both live in `Sprocket.toml`:

```toml
# Sprocket.toml
[lints]
unused-variable = "warn"
empty-block = "allow"
naming = "warn"
type = "deny"

[lints.nullability]
level = "deny"       # "allow", "warn", or "deny"
rule = "enforce"     # or: default = "nullable" / default = "non-null"
```

Workspace defaults use `[workspace.lints]`, and each member's `[lints]`
overrides those defaults:

```toml
# workspace root Sprocket.toml
[workspace.lints]
unused-variable = "warn"

[workspace.lints.nullability]
level = "deny"
default = "nullable"
```

The `nullability` rule requires `@Nullable`/`@NonNull` on reference-typed
fields, parameters, local variables, and method return types when configured
as `enforce`. In `default = ...` mode, declarations without an annotation use
the configured fallback. `@NonNull` values infer normally; calling a method
directly on a `@Nullable` (or default-nullable) value reports a diagnostic.
The CLI also accepts `--nullability enforce|nullable|non-null` and
`--no-nullability` to override the manifest.

## OpenJDK javac compatibility

For a broader measurement than the hand-picked parity tests,
`scripts/javac_compat.py` compiles every `.java` file in the pinned OpenJDK
`test/langtools/tools/javac` corpus with both OpenJDK `javac` and
`sprocket-javac`, comparing the generated class files byte-for-byte.
`.github/workflows/javac-compatibility.yml` runs the benchmark in CI and
appends each result to `compat/history.jsonl`. The graph below is rendered
from that history by the benchmark script.

OpenJDK is tracked as the `vendor/openjdk` git submodule, so the tested
revision is pinned by the repository's gitlink and listed in `.gitmodules`.
`scripts/javac_compat.py fetch` materializes only the corpus directory as a
shallow partial clone instead of checking out the entire JDK tree;
`compat/config.json` selects the path inside the submodule.

![sprocket-javac compatibility history](docs/javac-compatibility.svg)

See [docs/javac-compatibility.md](docs/javac-compatibility.md) for the current
compatibility rates, methodology, and latest run details. The full latest
report is stored in `compat/latest.json`.

To run the benchmark locally:

```console
$ python3 scripts/javac_compat.py fetch
$ cargo build --release -p sprocket-javac --bin sprocket-javac
$ python3 scripts/javac_compat.py benchmark \
    --compiler target/release/sprocket-javac
```

`python3 scripts/javac_compat.py render` re-renders the graph and report from
the saved history without re-running the benchmark.

## OpenJDK javac performance

`scripts/javac_perf.py` measures how `sprocket-javac` compares with OpenJDK
`javac` on a fixed workload from the same pinned OpenJDK corpus. Each compiler
runs in a fresh process, compiles every benchmark source in isolation inside a
batch helper, and records wall time, CPU time, peak RSS, CPU instructions
(Callgrind `Ir`), allocation counts and bytes, I/O bytes, page faults, and
disk I/O. `.github/workflows/javac-performance.yml` runs the benchmark in CI,
appends the result to `perf/history.jsonl`, and renders the history graph and
report from that history alongside the compatibility measurement.

![sprocket-javac performance history](docs/javac-performance.svg)

See [docs/javac-performance.md](docs/javac-performance.md) for the latest
comparison, methodology, and benchmark workload. The full latest report is
stored in `perf/latest.json` and the workload is selected by `perf/config.json`.

To run the benchmark locally (requires Valgrind for CPU instructions, a C
compiler for the allocation/I/O helpers, and a JDK):

```console
$ python3 scripts/javac_perf.py fetch
$ cargo build --release -p sprocket-javac --bin sprocket-javac
$ python3 scripts/javac_perf.py benchmark \
    --compiler target/release/sprocket-javac
```

`python3 scripts/javac_perf.py render` re-renders the performance graph and
report from the saved history without re-running the benchmark.

## `Sprocket.toml`

```toml
[package]
name = "hello"
version = "0.1.0"
edition = "21"                 # Java release (8/11/17/21/...); 2015/2018/2021/2024 also map to 8/11/17/21
# java-version = "21"          # alias for edition
main-class = "hello.Main"      # used by `run` and the jar manifest
authors = ["Ada Lovelace"]
description = "An example package"
license = "Apache-2.0"

[dependencies]
# Canonical Maven coordinate form:
"com.google.guava:guava" = "33.4.0-jre"
# Inline table with options:
"org.apache.commons:commons-lang3" = { version = "3.17.0", scope = "compile" }
# Common short aliases also work (`guava`, `gson`, `commons-lang3`, `junit`, ...):
gson = "2.11.0"
# Or spell out the group/artifact explicitly:
my-lib = { group = "com.example", artifact = "my-lib", version = "1.2.3" }

[dev-dependencies]
junit = "4.13.2"
"org.junit.jupiter:junit-jupiter" = "5.11.4"

# Annotation processors / build-time dependencies go on javac's processor path.
[build-dependencies]
lombok = "1.18.48"

[repositories]
# Maven Central is enabled by default. Add extra repositories or disable it:
central = false
internal = "https://repo.example.com/maven/"
local = "file:///home/me/.m2/repository"
```

### Dependency options

String values are exact Maven versions, dynamic Gradle-style versions (`1.+`,
`latest.release`), or Maven ranges (`[1.0,2.0)`). Inline tables accept:

```toml
[dependencies]
"com.google.guava:guava" = { version = "33.4.0-jre", exclude = ["com.google.guava:failureaccess"] }
"com.example:optional-dep" = { version = "1.0.0", optional = true }
"com.example:no-transitive" = { version = "1.0.0", transitive = false }
"com.example:tools" = { version = "1.0.0", scope = "runtime" }
"com.example:native" = { version = "1.0.0", classifier = "linux-x86_64" }
"com.example:model" = { version = "1.0.0", type = "test-jar", scope = "test" }
```

- `scope`: `compile` (default), `runtime`, `test`, `provided`/`compileOnly`, or
  `annotationProcessor`.
- Exclusions accept `"group:artifact"`, `"group:*"`, `"*:artifact"`, or tables
  `{ group = "...", artifact = "..." }`.
- `transitive = false` resolves only the direct artifact.
- `optional = true` makes the dependency opt-in through `[features]` (or an
  implicit feature named after the dependency key).
- `features = [...]` enables features of a workspace path dependency;
  `default-features = false` disables its default features.
- `force = true` pins a direct dependency version during conflict resolution.
- Conflicts are resolved Gradle-style: the highest requested Maven version
  wins unless a dependency is forced.
- Maven parent POMs, properties, dependency management, imported BOMs,
  exclusions, optional dependencies, scopes, classifiers, packaging types, and
  relocations are understood while resolving transitive dependencies.

### Features

Optional dependencies and feature flags work like Cargo features. Java has no
compile-time `cfg` attributes, so features affect dependency resolution,
classpaths, build scripts, fingerprinting, and metadata instead of source
conditional compilation.

```toml
[dependencies]
"com.example:json-support" = { version = "1.0.0", optional = true }
"com.example:extra" = { version = "1.0.0", optional = true }
shared = { path = "../shared", default-features = false, features = ["fast"] }

[features]
default = ["json"]
json = ["dep:json-support"]
extra = ["dep:extra", "shared/extra"]
```

- Optional dependencies are disabled by default and only appear on compile,
  processor, runtime, and test classpaths when enabled by a feature.
- Every optional dependency creates an implicit feature with the same name as
  its dependency key, unless a `dep:<key>` entry is used anywhere in
  `[features]`. For example, an optional dependency named `gson` can be enabled
  with `--features gson`, or with a feature that lists `dep:gson`.
- Feature entries may reference other features, `dep:<dependency>` to enable an
  optional dependency, `dependency/feature` to enable a feature on a workspace
  path dependency, or `dependency?/feature` to forward a feature only when the
  optional dependency is already enabled.
- Features are enabled transitively and unified across selected workspace
  members and their workspace dependencies. Dependency tables can request
  features with `features = [...]` and disable defaults with
  `default-features = false`.
- The `default` feature is enabled unless `--no-default-features` is passed.
  `--all-features` enables every feature of the selected packages. Plain
  `--features` names apply to selected packages; `package/feature` selects a
  workspace member explicitly.
- Feature selection is part of build and test fingerprints. The lock file still
  records the full dependency graph, including optional dependencies, so
  `--locked` remains stable when feature flags change.

### Source sets, targets, and compiler options

The standard Maven/Gradle layout is used by default:

- main sources: `src/main/java`
- main resources: `src/main/resources`
- test sources: `src/test/java`
- test resources: `src/test/resources`

Custom layouts can be configured:

```toml
[lib]
name = "hello"                              # jar name (defaults to package name)
path = "src/main/java"                      # main source root
paths = ["build/generated/sources/main"]    # additional main source roots
resources = ["src/main/resources"]          # string or array

[test]
path = "src/test/java"
resources = "src/test/resources"

[[bin]]
name = "app"
main-class = "com.example.App"

[build]
release = "21"                              # overrides package edition for javac --release
encoding = "UTF-8"
parameters = true                           # pass -parameters to javac (default: true)
javac-args = ["-Xlint:deprecation"]         # extra arguments passed to javac
```

If no `main-class` / `[[bin]]` is configured, `sprocket run` and the jar
manifest auto-detect a single `public static void main` method in the main
sources. Modular projects containing `module-info.java` are compiled with the
dependency jars on `--module-path`.

Build artifacts live under `target/<profile>/`: compiled classes in
`classes/` (or `test-classes/`), the packaged jar in `<lib-name>.jar`, and
incremental fingerprints in `.sprocket/`. In a workspace, member-specific
directories live under `target/<profile>/<member>/`, with jars alongside each
other in `target/<profile>/`. `--release` selects the `release`
profile (`target/release/`), while the default profile is `target/debug/`.
The entire build is skipped when sources, resources, compiler options, and the
dependency classpath are unchanged.


## Build scripts

Packages can run a build script before compilation to generate sources,
process resources, supply extra compile classpath entries, embed classes into
the final jar, and customize jar manifest attributes:

```toml
[build]
script = "build.rhai"
```

The script path is relative to the package root. Sprocket selects a script
engine by file extension; Rhai (`.rhai`) is built in, and the execution layer is
abstracted behind an internal `BuildScriptEngine` trait so other languages can
be added without changing the build pipeline.

Build scripts run in a fresh output directory (`out_dir()`) before sources are
collected and fingerprinted. If the script, the selected feature set, or any
file registered with `rerun_if_changed` is unchanged, the previous outputs and
fingerprint are reused. `--offline` prevents `download` from fetching uncached files. Downloaded
files can be persisted under `cache_dir()` (by default
`~/.sprocket/build-cache`, or under `SPROCKET_HOME`).

Available Rhai functions:

- Context: `project_dir()`, `out_dir()`, `cache_dir()`, `package_name()`,
  `package_version()`, `profile()` (`"debug"` or `"release"`), `offline()`,
  `features()` / `enabled_features()` (enabled feature names),
  `has_feature(name)` / `feature_enabled(name)` / `is_feature_enabled(name)`
  (whether a feature is enabled for the package being built)
- Script outputs:
  - `add_source_dir(path)` — adds generated Java source roots to compilation
  - `add_resource_dir(path)` — adds generated resources; files override package
    resources with the same relative path
  - `add_classpath(path)` — adds jars or directories to the compile classpath
  - `embed_jar(path)` — merges a jar's entries into the final output jar
    (manifests and signature files are skipped)
  - `set_manifest_attribute(key, value)` — adds/overrides jar manifest entries
  - `rerun_if_changed(path)` — registers an input file or directory for cache
    invalidation
- Files and network: `read_file`, `write_file`, `copy_file`, `create_dir`,
  `exists`, `download(url, dest)`, `unzip(archive, dest)`, `replace_all(text,
  from, to)`, `parse_json(text)`, `print(...)`

Relative paths in script host calls and output directives are resolved against
the package root; absolute paths (for example values returned by `out_dir()` or
`cache_dir()`) are used as-is. `write_file` and `download` create parent
directories automatically, and `download` reuses an existing destination file.

## Workspaces

Sprocket supports Cargo-style workspaces. A virtual workspace root has a
`Sprocket.toml` containing only `[workspace]`; every member has its own
`Sprocket.toml` in a directory listed by `members`:

```toml
# Sprocket.toml at the workspace root
[workspace]
members = ["lib", "app", "modules/*"]
exclude = ["modules/experimental"]
default-members = ["app"]
```

`members` accepts explicit relative directories and `*`/`**`/`?` glob
patterns. A workspace root may also have its own `[package]` section; the root
package is then a member too.

Shared configuration can be inherited by members (Cargo syntax):

```toml
# workspace root Sprocket.toml
[workspace.package]
version = "1.0.0"
edition = "21"

[workspace.dependencies]
"com.google.guava:guava" = "33.4.0-jre"

# lib/Sprocket.toml
[package]
name = "lib"
version.workspace = true
edition.workspace = true

[dependencies]
"com.google.guava:guava" = { workspace = true }
```

Members can depend on each other with Cargo-style path dependencies. The
dependency name is the target member's package name:

```toml
# app/Sprocket.toml
[dependencies]
lib = { path = "../lib" }

[dev-dependencies]
test-support = { path = "../test-support" }
```

Workspace behaviour:

- A single shared `Sprocket.lock` is written at the workspace root and locks
  all members and their external Maven dependencies together.
- All build artifacts go under the workspace root's `target/<profile>/`.
  Member class outputs and fingerprints are namespaced under
  `target/<profile>/<member>/`, while jars are written to
  `target/<profile>/<jar-name>.jar`.
- Building a member automatically builds its workspace path dependencies in
  topological order first; cycles and undeclared path dependencies are errors.
- Compile/runtime dependencies of a workspace dependency propagate to its
  consumers; dev- and build-dependencies do not propagate. `sprocket test`
  builds internal test dependencies before compiling tests. Selected features
  and dependency feature requests propagate through workspace path
  dependencies and are unified across the workspace.
- At a virtual workspace root, `sprocket build`, `check`, and `test` operate on
  `default-members` (all members if not specified). Running from a member
  directory operates on that member. Use `-p <package>` or `--workspace` to
  select members explicitly.
- `sprocket new <dir>` inside a workspace adds the new package to
  `workspace.members` when it is not already covered by a glob; `sprocket add`
  operates on the current member (or `-p <package>` at the workspace root).
- `sprocket run` requires exactly one selected member when no `--bin` uniquely
  identifies one; run from the member directory or use `-p <package>`.

## `Sprocket.lock`

`Sprocket.lock` is generated automatically and is committed alongside the
manifest. It pins exact versions, the Maven repository source, and SHA-256 jar
checksums:

```toml
# This file is automatically @generated by Sprocket.
# It is not intended for manual editing.

version = 4

[[package]]
name = "hello"
version = "0.1.0"
dependencies = ["com.google.guava:guava"]

[[package]]
name = "com.google.guava:guava"
version = "33.4.0-jre"
source = "registry+https://repo1.maven.org/maven2"
checksum = "b918c98a7e44dbe94ebd9fe3e40cddaadb5a93e6a78eb6008b42df237241e538"
dependencies = ["com.google.guava:failureaccess"]
```

`--locked` fails if the manifest requires changing the lock file. `--offline`
never makes HTTP requests and uses the local cache (`~/.sprocket/registry`,
overridable with `SPROCKET_HOME`). `--frozen` combines both.

## GitHub dependency updates

Dependabot does not support the `Sprocket.toml` ecosystem. Sprocket instead
provides `sprocket outdated` and a reusable GitHub Actions workflow that runs on
a daily schedule and opens or updates a tracking issue when newer Maven releases
are available:

```yaml
# .github/workflows/dependency-updates.yml
name: Dependency updates

on:
  schedule:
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

See [docs/github-dependency-updates.md](docs/github-dependency-updates.md) for
details and options.

## JDK and tooling

Sprocket can download and manage Eclipse Temurin JDKs itself, similar to how
rustup manages Rust toolchains. Installed JDKs live under `~/.sprocket/jdk/`
(overridable with `SPROCKET_HOME`):

```console
$ sprocket jdk install 21
 Downloading Temurin 21.0.13.1+2-LTS (JDK 21)
  Extracting OpenJDK21U-jdk_x64_linux_hotspot_21.0.13.1_2.tar.gz
   Installed 21 (Temurin jdk-21.0.13.1+2, OpenJDK 21.0.13.1+2-LTS)
     Default JDK 21
$ sprocket jdk list
21 (Temurin jdk-21.0.13.1+2, OpenJDK 21.0.13.1+2-LTS) (default)
$ sprocket jdk default 21
$ sprocket jdk current
21 (Temurin jdk-21.0.13.1+2, OpenJDK 21.0.13.1+2-LTS) (default)
```

Versions are JDK major versions such as `8`, `17`, `21`, or `25` (the
`temurin-` prefix and the `1.8` alias are also accepted). The first installed
JDK becomes the default. Downloads come from the Adoptium API, are verified
against the published SHA-256 checksum, and are unpacked to
`~/.sprocket/jdk/<version>`. Use `--force` with `jdk install` to reinstall an
existing version, and `--offline` to avoid network access. Set
`SPROCKET_JDK=<version>` to override the default for a single invocation.

Sprocket invokes the native `javac` (as fallback) and `java` commands from the JDK. Tool
lookup order is:

1. `SPROCKET_JAVAC` / `SPROCKET_JAVA` environment variables
2. The active JDK installed by `sprocket jdk` (`SPROCKET_JDK` or
   `~/.sprocket/jdk/default`)
3. `javac` / `java` on `PATH`
4. `$JAVA_HOME/bin/javac` / `$JAVA_HOME/bin/java`

`javac` is invoked with an argument file to support large source trees without
hitting command-line length limits. `sprocket build -v` prints the full
`javac` command line before executing it.

## Migrating from Gradle

See [docs/gradle-migration.md](docs/gradle-migration.md) for a mapping from
`build.gradle` / `build.gradle.kts` concepts to `Sprocket.toml`. In most single
module Java projects, migrating is just a matter of moving dependencies,
repositories, source-set paths, the Java release, and `mainClass` into
`Sprocket.toml`.
