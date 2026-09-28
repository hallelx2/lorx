#!/usr/bin/env bash
# Creates a Lorx cloud runner machine (HAL-1707):  deploy/gcp/runner/create.sh lorx-runner-2
# It has no service account (jobs run arbitrary code and must reach nothing in the project),
# stops itself when idle, and lorx-server starts it when jobs wait (add it to a
# [[runner_pools]] entry). Then register it once, as its runner user, with a token from
# Settings, Runners:
#   gcloud compute ssh NAME --zone ZONE -- sudo -u runner -i bit runner register --token lorx_rr_…
#   gcloud compute ssh NAME --zone ZONE -- sudo systemctl enable --now lorx-runner
set -euo pipefail
NAME="${1:?usage: create.sh NAME [MACHINE_TYPE]}"
TYPE="${2:-e2-standard-2}"
PROJECT="${PROJECT:-hallelx2}"
ZONE="${ZONE:-europe-west1-b}"
case "$NAME" in lorx-runner-*) ;; *) echo "name it lorx-runner-…: lorx-server may start only those" >&2; exit 2 ;; esac
gcloud compute instances create "$NAME" --project "$PROJECT" --zone "$ZONE" \
  --machine-type "$TYPE" --image-family debian-12 --image-project debian-cloud \
  --boot-disk-size 30GB --boot-disk-type pd-balanced \
  --no-service-account --no-scopes --labels lorx=runner \
  --metadata-from-file startup-script="$(dirname "$0")/startup.sh"
