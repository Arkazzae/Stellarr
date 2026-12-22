#!/usr/bin/env bash
# Follows the run a workflow began for the push this job runs for, and asks for
# it again when GitHub had no Mac for it.
#
#   bash desktop/tools/macos-again.sh desktop-macos.yml
#
# GitHub drops a job it found no machine for within a quarter of an hour. Such
# a job ends as cancelled, never had a runner and took no step, while its run
# ends as failed. Only that is asked for again. A run in which any job failed
# on a machine, timed out or was stopped by somebody stays as it is.
set -euo pipefail
workflow=$1
attempts=${ATTEMPTS:-6}
every=${EVERY:-60}
repository=repos/$GITHUB_REPOSITORY/actions

find_run() {
    gh api -X GET "$repository/workflows/$workflow/runs" -f "head_sha=$GITHUB_SHA" -f "branch=$GITHUB_REF_NAME" \
        -f event=push -f per_page=1 --jq '.workflow_runs[0].id // empty'
}
id=
for _ in 1 2 3; do
    id=$(find_run) || id=
    [[ -z $id ]] || break
    sleep "$every"
done
if [[ -z $id ]]; then
    echo "$workflow began no run for $GITHUB_SHA, so there is none to follow."
    exit 0
fi

# The attempt that was last asked to be repeated; GitHub shows it a while yet.
asked=0
refused=0
while :; do
    if ! read -r status conclusion attempt url < <(gh api "$repository/runs/$id" \
        --jq '"\(.status) \(.conclusion) \(.run_attempt) \(.html_url)"'); then
        echo 'GitHub gave no answer; asking again.'
    elif [[ $status == completed && $attempt != "$asked" ]]; then
        if [[ $conclusion != failure ]]; then
            echo "Attempt $attempt ended as $conclusion: $url"
            exit 0
        fi
        if read -r dropped others < <(gh api "$repository/runs/$id/jobs?per_page=100" --jq '
            [.jobs[] | select(.conclusion != "success" and .conclusion != "skipped")
                | .conclusion == "cancelled" and (.runner_id // 0) == 0 and (.steps | length) == 0]
            | "\(map(select(.)) | length) \(map(select(. | not)) | length)"'); then
            if (( others > 0 || dropped == 0 )); then
                echo "Attempt $attempt had its machines and failed, so it stays as it is: $url"
                exit 0
            elif (( attempt >= attempts )); then
                echo "::error::GitHub had no Mac in $attempt attempts, so what needs one was not done. Ask again later: gh run rerun $id --failed"
                exit 1
            elif gh api --silent -X POST "$repository/runs/$id/rerun-failed-jobs"; then
                echo "GitHub had no Mac in attempt $attempt; asked again."
                asked=$attempt
            elif (( ++refused == 10 )); then
                echo "::error::GitHub had no Mac in attempt $attempt and does not let the run be repeated, so what needs one was not done: $url"
                exit 1
            fi
        fi
    fi
    sleep "$every"
done
