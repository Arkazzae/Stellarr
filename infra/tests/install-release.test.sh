# shellcheck shell=bash
# Sourced by install.test.sh, which supplies the isolated installer harness.
case_release_choices() {
  new_case release-series
  local dir channel="$http/stellarr.online/server-downloads/1.4"
  echo 1.4.3 >"$channel"
  mkdir -p "$raw/server-v1.4.3"
  cp "$fixtures/compose-1.4.0" "$raw/server-v1.4.3/docker-compose.yml"
  cp "$fixtures/env.example" "$raw/server-v1.4.3/.env.example"
  release 1.5.0
  run --yes --version 1.4
  expect_success
  expect_line "$home/stellarr/.env" STELLARR_VERSION=1.4.3
  expect_line "$home/stellarr/.env" STELLARR_TRACK=1.4
  expect_called "/server-v1.4.3/docker-compose.yml"
  expect_called "image inspect ghcr.io/arkazzae/stellarr:1.4.3"
  expect_not_called "/server-v1.5.0/docker-compose.yml"

  # In the absence of a new choice, re-running follows the stored series.
  : >"$case_dir/calls"
  run --yes --no-start
  expect_success
  expect_line "$home/stellarr/.env" STELLARR_VERSION=1.4.3
  expect_called "stellarr.online/server-downloads/1.4"
  expect_not_called "stellarr.online/server-downloads/latest"

  for bad in 1.4.5-rc.1 1.5.0 malformed; do
    echo "$bad" >"$channel"
    run --yes --no-start
    expect_failure
    expect_shown "Invalid server version for the 1.4 track"
  done

  # latest is written as itself, with the Compose files of the release it is.
  new_case release-latest
  release 1.5.0
  run --yes --no-start --version latest
  expect_success
  expect_line "$home/stellarr/.env" STELLARR_VERSION=latest
  [[ $(assignments STELLARR_TRACK "$home/stellarr/.env") -eq 0 ]] || fail ".env sets STELLARR_TRACK beside latest."
  expect_called "/server-v1.5.0/docker-compose.yml"
  expect_shown "Latest release is 1.5.0"

  # An installation an earlier installer pinned while it tracked latest moves
  # to the moving tag, and the track goes.
  new_case release-latest-from-track
  dir="$home/stellarr"
  installed "$dir" 1.4.0
  echo STELLARR_TRACK=latest >>"$dir/.env"
  release 1.5.0
  run --yes --no-start
  expect_success
  expect_line "$dir/.env" STELLARR_VERSION=latest
  [[ $(assignments STELLARR_TRACK "$dir/.env") -eq 0 ]] || fail "STELLARR_TRACK=latest stayed."
  expect_line "$dir/.env" STELLARR_RESEND_API_KEY=abc123

  # Following latest, a container newer than the latest release is not
  # replaced by it.
  new_case release-latest-behind-container
  dir="$home/stellarr"
  installed "$dir" 1.5.0
  follow_latest "$dir"
  container "$dir" 1.5.0
  release 1.4.0
  cp "$dir/.env" "$case_dir/env-before"
  run --yes
  expect_failure
  expect_shown "Stellarr 1.5.0 is installed, and 1.4.0 is older"
  expect_not_called "pull"
  cmp -s "$case_dir/env-before" "$dir/.env" || fail ".env changed."

  # A pinned release newer than latest stays pinned rather than following
  # latest back to an older image.
  new_case release-newer-pin-stays
  dir="$home/stellarr"
  installed "$dir" 1.5.0
  container "$dir" 1.5.0
  release 1.5.0
  release 1.4.0
  run --yes
  expect_success
  expect_shown "Latest release is 1.4.0; 1.5.0, which is newer, stays"
  expect_line "$dir/.env" STELLARR_VERSION=1.5.0
  expect_not_called "image inspect ghcr.io/arkazzae/stellarr:latest"

  new_case release-explicit-ref
  mkdir -p "$raw/feature/compose"
  cp "$fixtures/compose-1.5.0" "$raw/feature/compose/docker-compose.yml"
  cp "$fixtures/env.example" "$raw/feature/compose/.env.example"
  run --yes --version 1.4.0 --ref feature/compose
  expect_success
  expect_line "$home/stellarr/.env" STELLARR_VERSION=1.4.0
  expect_called "/feature/compose/docker-compose.yml"
  expect_called "image inspect ghcr.io/arkazzae/stellarr:1.4.0"
  expect_shown "Using Compose and settings files from feature/compose"

  new_case release-prerelease-downgrade
  installed "$home/stellarr" 1.4.0
  container "$home/stellarr" 1.5.0-rc.10
  run --yes --version 1.5.0-rc.2 --ref main
  expect_failure
  expect_shown "1.5.0-rc.2 is older"
  expect_not_called "/main/docker-compose.yml"

  new_case release-custom-tag
  dir="$home/stellarr"
  installed "$dir" 1.4.0
  sed 's/^STELLARR_VERSION=.*/STELLARR_VERSION=experimental/' "$dir/.env" >"$case_dir/env-before"
  cp "$case_dir/env-before" "$dir/.env"
  run --yes --no-start
  expect_failure
  expect_shown "experimental is not an exact release"
  expect_not_called "/server-downloads/latest"
  cmp -s "$case_dir/env-before" "$dir/.env" || fail "a custom image tag was changed."

  new_case release-custom-image
  dir="$home/stellarr"
  installed "$dir" 1.4.0
  printf '%s\n' 'STELLARR_IMAGE=localhost:5000/testing/stellarr:edge' >>"$dir/.env"
  cp "$dir/.env" "$case_dir/env-before"
  run --yes --no-start
  expect_failure
  expect_shown "The installation uses a custom image"
  expect_not_called "/server-downloads/latest"
  cmp -s "$case_dir/env-before" "$dir/.env" || fail "a custom image was changed."
}
