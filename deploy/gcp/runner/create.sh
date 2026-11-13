#!/usr/bin/env bash
# Creates a Lorx cloud runner machine (HAL-1707):  deploy/gcp/runner/create.sh lorx-runner-2
# Run setup-project.sh once first. The machine has no service account (jobs run arbitrary code
# and must reach nothing in the project) and no inbound traffic but SSH through IAP. It stops
# itself when idle, and Google stops it after 6 hours running whatever happens (a backstop:
# lorx-server starts it afresh when jobs wait). Add it to a [[runner_pools]] entry: that is all.
# The first time lorx-server starts it, it writes a one-time registration token into its
# metadata, and startup.sh registers the machine with it (HAL-1714). Nobody registers it by hand.
# Its first boot, here, installs the toolchain (a few minutes) and, with no token yet, powers the
# machine off five minutes later; lorx-server then seeds it and starts it when jobs wait.
#
# The runners live in vectorless-prod and the server in mbprep-selfhosted (HAL-5708): the account
# with the credits, and each project has its own 12-vCPU cap, which the server's project could not
# spare. lorx-runner-2 is a c2d-standard-8 and lorx-runner-3 a c2d-standard-4 (12 vCPUs together).
# Before HAL-5708 the default was e2-standard-8 (HAL-2254): measured on Lorx's own tests (HAL-1624), a warm `test` job
# takes 4m 02s there against 11m 28s on an e2-standard-2, for $0.020 against $0.014 a job, and a
# stopped machine costs only its disk. Debian 13, with git built at production's version from
# build-git.sh (in the metadata, as is the version: deploy/gcp/GIT_VERSION, which deploy.sh uses
# for the server too), since Lorx's tests need what the server needs (HAL-2156).
set -euo pipefail
NAME="${1:?usage: create.sh NAME [MACHINE_TYPE]}"
TYPE="${2:-c2d-standard-8}"
PROJECT="${PROJECT:-vectorless-prod}"
ZONE="${ZONE:-europe-west1-b}"
HERE="$(cd "$(dirname "$0")" && pwd)"
GIT_VERSION="${GIT_VERSION:-$(tr -d '[:space:]' < "$HERE/../GIT_VERSION")}"
case "$NAME" in lorx-runner-*) ;; *) echo "name it lorx-runner-…: lorx-server may start only those" >&2; exit 2 ;; esac
gcloud compute instances create "$NAME" --project "$PROJECT" --zone "$ZONE" \
  --machine-type "$TYPE" --image-family debian-13 --image-project debian-cloud \
  --boot-disk-size 100GB --boot-disk-type pd-balanced \
  --no-service-account --no-scopes --labels lorx=runner --tags lorx-runner \
  --max-run-duration 6h --instance-termination-action STOP \
  --metadata-from-file startup-script="$HERE/startup.sh",lorx-build-git="$HERE/../build-git.sh" \
  --metadata lorx-git-version="$GIT_VERSION"
