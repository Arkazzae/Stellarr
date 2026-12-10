# Stellarr Installer (`init/installer/`)

`stellarr-installer` deploys and updates Docker Compose installations of Stellarr on Linux and macOS hosts. The root [`install.sh`](../../install.sh) (`https://raw.githubusercontent.com/Arkazzae/Stellarr/main/install.sh`) downloads the matching platform binary from `stellarr.online/server-downloads/`, checks its SHA-256 manifest, and forwards all arguments. With a signed-in GitHub CLI that supports `gh attestation verify --source-ref`, it first verifies the binary against the GitHub attestation for `.github/workflows/release.yml` at the selected server tag and runs nothing that fails it. Without one it continues on the checksum alone and says so in the line that names the installer (`attestation skipped (no gh)`); `STELLARR_INSTALLER_REQUIRE_ATTESTATION=1` stops instead. In a terminal a line with a twinkling star shows what it does meanwhile; a log gets the final line alone.

```bash
# Inspect CLI options via the hosted bootstrap script
curl -fsSL https://raw.githubusercontent.com/Arkazzae/Stellarr/main/install.sh | bash -s -- --help

# From this checkout, run the latest published installer
./install.sh --help

# Build and run directly from local Rust sources + local checkout image
cargo run --locked --manifest-path init/installer/Cargo.toml -- --dir . --build
```

Use `STELLARR_INSTALLER_VERSION` to pin a specific installer binary version, `STELLARR_INSTALLER_BIN` to use a pre-existing local binary, and `--version TAG` to choose the target Stellarr server image tag.

## Execution sequence

1. **Host & Docker checks:** Verifies OS/arch and Docker Compose `2.24+` (using `sudo` on Linux when needed and offering Docker Engine installation).
2. **Locking & recovery:** Acquires file locks on the install directory and Docker daemon, recovering any interrupted prior file publication before reading `.env`.
3. **Configuration & ports:** Resolves target release (or `--build`), prepares staged Compose/env files, and checks host port availability while preserving ports already bound by an existing Stellarr container.
4. **Validation & pull:** Validates the staged Compose configuration and pulls/builds images (`--no-start` stops after file validation). In a terminal the pull's progress comes from `docker compose --progress json` (Compose 2.29+), with a quiet pull where Compose lacks it.
5. **Atomic publication:** Backs up replaced files, writes a recovery journal, swaps `docker-compose.yml` and `.env` atomically, and re-verifies resolved Compose config at the final paths.
6. **Activation & readiness:** Runs `docker compose up -d`, polls `stellarr-init health` up to `STELLARR_START_TIMEOUT` (`300 s` default), and prints the HTTPS URL and setup code.

While a step runs, a terminal shows it on one redrawn activity line; a log hears of it only every 30 s. Quick questions to Docker, Compose and the port tools stop the run after 30 s without an answer (`Docker does not answer`); pulls, the start and builds have no such limit.

## Source layout

| File | Responsibility |
| --- | --- |
| `src/main.rs`, `src/cli.rs` | Entrypoint, exit codes, fault reports, CLI flags, and `STELLARR_*` env mapping |
| `src/flow.rs`, `src/flow/deploy.rs` | End-to-end install/update orchestration, Compose staging, image pulls, and activation |
| `src/pull.rs` | Reading Compose's JSON pull progress and its errors |
| `src/install_plan.rs`, `src/envfile.rs` | Directory/daemon locks, backup/journal recovery, and Compose-compatible `.env` rewriting |
| `src/checks.rs`, `src/ports.rs` | Domain/IP/port/tag validators and active listener detection (`ss`, `lsof`, `netstat`) |
| `src/http.rs`, `src/ui.rs`, `src/sys.rs` | `rustls` HTTPS client, interactive/TTY output, and Unix process/clock/disk primitives |

## Building, testing, and releases

```bash
cargo fmt --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked --features test-seams
bash ../../infra/tests/install.test.sh
```

- `test-seams` (never enabled in release builds) stubs HTTPS responses, OS identity, UID, and wall clocks for deterministic testing in `infra/tests/install.test.sh`.
- Pushing a `server-vX.Y.Z` tag builds static binaries for `x86_64-unknown-linux-musl`, `aarch64-unknown-linux-musl`, `x86_64-apple-darwin`, and `aarch64-apple-darwin`, publishing them with SHA-256 manifests as a versioned OCI bundle on GHCR served via `stellarr.online/server-downloads/`.
