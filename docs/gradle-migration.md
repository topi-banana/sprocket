# Migrating a Gradle project to Sprocket

Sprocket intentionally mirrors Cargo's manifest shape. Most Gradle Java
projects can be migrated by copying dependency coordinates and compiler
settings into `Sprocket.toml`. The standard Maven/Gradle source layout
(`src/main/java`, `src/main/resources`, `src/test/java`,
`src/test/resources`) is the default and needs no configuration.

## Project skeleton

Typical `build.gradle`:

```groovy
plugins {
    id 'java'
    id 'application'
}

group = 'com.example'
version = '1.0.0'

java {
    toolchain {
        languageVersion = JavaLanguageVersion.of(21)
    }
}

application {
    mainClass = 'com.example.App'
}

repositories {
    mavenCentral()
}

dependencies {
    implementation 'com.google.guava:guava:33.4.0-jre'
    implementation 'org.apache.commons:commons-lang3:3.17.0'
    compileOnly 'org.projectlombok:lombok:1.18.48'
    annotationProcessor 'org.projectlombok:lombok:1.18.48'
    runtimeOnly 'org.slf4j:slf4j-simple:2.0.16'
    testImplementation 'org.junit.jupiter:junit-jupiter:5.11.4'
}
```

Equivalent `Sprocket.toml`:

```toml
[package]
name = "my-app"
version = "1.0.0"
edition = "21"
main-class = "com.example.App"

[dependencies]
"com.google.guava:guava" = "33.4.0-jre"
"org.apache.commons:commons-lang3" = "3.17.0"
"org.projectlombok:lombok" = { version = "1.18.48", scope = "provided" }
"org.slf4j:slf4j-simple" = { version = "2.0.16", scope = "runtime" }

[dev-dependencies]
"org.junit.jupiter:junit-jupiter" = "5.11.4"

[build-dependencies]
"org.projectlombok:lombok" = "1.18.48"
```

Then run `sprocket build`, `sprocket run`, or `sprocket test`.

## Mapping table

| Gradle | Sprocket |
| --- | --- |
| `group = 'com.example'` + `version = '1.0.0'` | `[package] name` (use the artifact name) and `version` |
| `java.toolchain.languageVersion = 21` / `sourceCompatibility` | `edition = "21"` (or `[build] release = "21"`) |
| `application { mainClass = '...' }` | `[package] main-class = "..."` or `[[bin]] main-class = "..."` |
| `mavenCentral()` | default behaviour (no configuration required) |
| `maven { url = uri("https://...") }` | `[repositories] my-repo = "https://..."` |
| `mavenLocal()` | `[repositories] local = "file:///home/you/.m2/repository"` |
| `implementation 'g:a:v'` | `[dependencies] "g:a" = "v"` |
| `api 'g:a:v'` | `[dependencies] "g:a" = "v"` (all manifest dependencies are transitively exposed) |
| `compileOnly 'g:a:v'` | `[dependencies] "g:a" = { version = "v", scope = "provided" }` |
| `runtimeOnly 'g:a:v'` | `[dependencies] "g:a" = { version = "v", scope = "runtime" }` |
| `testImplementation 'g:a:v'` | `[dev-dependencies] "g:a" = "v"` |
| `annotationProcessor 'g:a:v'` | `[build-dependencies] "g:a" = "v"` |
| `implementation('g:a:v') { exclude group: 'x', module: 'y' }` | `"g:a" = { version = "v", exclude = ["x:y"] }` |
| `implementation('g:a:v') { transitive = false }` | `"g:a" = { version = "v", transitive = false }` |
| `force = true` / `resolutionStrategy.force` | `{ version = "v", force = true }` on the direct dependency |
| `sourceSets.main.java.srcDirs = [...]` | `[lib] path = "..."` / `[lib] paths = [...]` |
| `sourceSets.main.resources.srcDirs = [...]` | `[lib] resources = [...]` |
| `sourceSets.test.java.srcDirs = [...]` | `[test] path = "..."` / `[test] paths = [...]` |
| `sourceSets.test.resources.srcDirs = [...]` | `[test] resources = [...]` |
| `tasks.withType(JavaCompile) { options.compilerArgs += [...] }` | `[build] javac-args = [...]` |
| `options.encoding = 'UTF-8'` | `[build] encoding = "UTF-8"` |
| `options.compilerArgs += ['-parameters']` | `[build] parameters = true` (enabled by default; set `false` to disable) |
| `jar { manifest { attributes 'Main-Class': '...' } }` | `[package] main-class = "..."` |

## Dependency versions and platforms

Gradle version catalogs and `platform(...)` BOM constraints do not have a
direct TOML equivalent; write the concrete versions in `Sprocket.toml`.
Sprocket still resolves BOM imports, parent POMs, and dependency management
that appear *inside* published Maven POMs automatically.

Dynamic Gradle-style requirements (`1.+`, `latest.release`) and Maven ranges
(`[1.0,2.0)`) are supported. They resolve to an exact version stored in
`Sprocket.lock`; run `sprocket update` to refresh them.

## Features and optional dependencies

Gradle's optional dependencies and feature variants map to Sprocket's
`optional = true` dependencies and `[features]` table:

```toml
[dependencies]
"com.example:json-support" = { version = "1.0.0", optional = true }

[features]
default = ["json"]
json = ["dep:json-support"]
```

Enable features with `sprocket build --features json` (or
`--no-default-features` / `--all-features`). Build scripts can inspect enabled
features with `has_feature("json")` / `features()`. Since Java has no
compile-time `cfg`, features switch dependency classpaths and can drive
conditional generation inside build scripts.

## Source layout and resources

- Default main source root: `src/main/java`
- Default main resources: `src/main/resources`
- Default test source root: `src/test/java`
- Default test resources: `src/test/resources`

Non-standard layouts are configured through `[lib]` and `[test]`. Annotation
processor output is written to `target/<profile>/generated-sources`, and test
classes are written to `target/<profile>/test-classes`.

## Multi-project builds

Gradle multi-project builds map to a Cargo/Sprocket workspace. Replace the
root `settings.gradle` / `build.gradle` project list with a virtual workspace
manifest, and keep a `Sprocket.toml` in each module directory:

```groovy
// settings.gradle
include 'lib', 'app'
// app/build.gradle
dependencies {
    implementation project(':lib')
}
```

```toml
# Sprocket.toml at the repository root
[workspace]
members = ["lib", "app"]

# lib/Sprocket.toml
[package]
name = "lib"
version = "1.0.0"
edition = "21"

# app/Sprocket.toml
[package]
name = "app"
version = "1.0.0"
edition = "21"
main-class = "com.example.App"

[dependencies]
lib = { path = "../lib" }
```

Shared versions and Java settings can be inherited through
`[workspace.package]` and `[workspace.dependencies]`:

```toml
[workspace.package]
version = "1.0.0"
edition = "21"

[workspace.dependencies]
"com.google.guava:guava" = "33.4.0-jre"
```

```toml
# member Sprocket.toml
[package]
name = "app"
version.workspace = true
edition.workspace = true

[dependencies]
"com.google.guava:guava" = { workspace = true }
```

Gradle configurations inside a member map to the same manifest sections as a
single-project build. `project(':lib')` becomes `lib = { path = "../lib" }`.
Build all default members from the workspace root with `sprocket build`, build
everything with `sprocket build --workspace`, or select a member with
`-p <name>`. The workspace shares one `Sprocket.lock` and one `target/`
directory. `sprocket test` builds internal dev/test dependencies first and
runs each selected member's tests.

## Tests

`Sprocket.toml` uses `[dev-dependencies]` for test libraries. `sprocket test`
compiles main and test sources, copies test resources, discovers JUnit 4 and
JUnit 5 test classes, and runs them with a generated Cargo-style runner.
JUnit 5 projects only need a Jupiter dependency; Sprocket fetches
`junit-platform-launcher` automatically when it is not already on the test
classpath. Use `sprocket test <filter>` to filter by class or method name and
`sprocket test --no-run` to only compile tests.

## Build scripts

Tasks that generate sources, process resource templates, fetch extra compile
classpath jars, embed jars into the output, or customize manifest attributes can
be implemented in a Rhai build script configured with `[build] script =
"build.rhai"`. See the "Build scripts" section of the README for the available
functions and caching behavior.

## Scope and limitations

Groovy/Kotlin build script execution and arbitrary Gradle plugins are outside
the core build path; move generated files into a Sprocket build script or
generate them ahead of time and point `[lib] paths` at them. Version catalogs
and `platform(...)` BOM constraints still need concrete versions in manifests
(transitive parent POMs and BOM imports found inside published POMs are
resolved automatically).
