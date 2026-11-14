#!/usr/bin/env bash
# Creates Lorx's Google Cloud resources (HAL-1544), idempotently: a static address, firewall
# rules, a data disk with daily snapshots, and the VM. Safe to run again; what exists is kept.
#
#   deploy/gcp/infra.sh
#
# Needs: gcloud signed in with access to the project, billing linked.
set -euo pipefail

PROJECT="${LORX_GCP_PROJECT:-mbprep-selfhosted}"
REGION="${LORX_GCP_REGION:-europe-west1}"
ZONE="${LORX_GCP_ZONE:-europe-west1-b}"
VM="${LORX_GCP_VM:-lorx-1}"
MACHINE="${LORX_GCP_MACHINE:-e2-small}"
DATA_DISK="$VM-data"
DATA_GB="${LORX_GCP_DATA_GB:-30}"
ADDRESS="$VM-ip"
TAG=lorx
g() { gcloud --project "$PROJECT" --quiet "$@"; }
exists() { g "$@" --format="value(name)" >/dev/null 2>&1; }
# ensure "<describe args>" <create args...>: creates it unless it exists, retrying through a
# flaky connection. Each retry first looks again, since a create whose answer was lost may
# still have happened.
ensure() {
  local describe=$1; shift
  local attempt
  for attempt in 1 2 3 4 5 6; do
    # shellcheck disable=SC2086
    exists $describe && return 0
    g "$@" && return 0
    echo "  attempt $attempt failed; retrying in $((attempt * 5))s" >&2
    sleep $((attempt * 5))
  done
  echo "could not create: $*" >&2
  return 1
}

ensure "compute addresses describe "$ADDRESS" --region "$REGION"" \
  compute addresses create "$ADDRESS" --region "$REGION" --network-tier PREMIUM

# Web from anywhere. The admin sshd, on 22 at first and on 2222 from host-setup.sh on, is
# reachable only through IAP. Port 22 opens to everyone when git over SSH takes it
# (deploy.sh --release-22 creates lorx-git-ssh).
ensure "compute firewall-rules describe lorx-web" \
  compute firewall-rules create lorx-web --network default --direction INGRESS \
       --allow tcp:80,tcp:443 --target-tags "$TAG" --source-ranges 0.0.0.0/0
ensure "compute firewall-rules describe lorx-admin-iap" \
  compute firewall-rules create lorx-admin-iap --network default --direction INGRESS \
       --allow tcp:2222,tcp:22 --target-tags "$TAG" --source-ranges 35.235.240.0/20

# Daily snapshots of the data disk, a week kept.
ensure "compute resource-policies describe lorx-daily --region "$REGION"" \
  compute resource-policies create snapshot-schedule lorx-daily --region "$REGION" \
       --daily-schedule --start-time 03:00 --max-retention-days 7 \
       --on-source-disk-delete keep-auto-snapshots
ensure "compute disks describe "$DATA_DISK" --zone "$ZONE"" \
  compute disks create "$DATA_DISK" --zone "$ZONE" --size "${DATA_GB}GB" \
       --type pd-balanced --resource-policies lorx-daily

# Its own identity, with no roles: not the default compute account, which holds Editor on the
# project. Anything running on the VM (an internet-facing git server) can get this account's
# token, so it gets exactly what it needs and nothing else (HAL-1548 grants its secrets).
SA="lorx-vm@$PROJECT.iam.gserviceaccount.com"
ensure "iam service-accounts describe $SA" \
  iam service-accounts create lorx-vm --display-name "Lorx VM (no roles beyond its own secrets)"

IP=
for attempt in 1 2 3 4 5 6; do
  IP=$(g compute addresses describe "$ADDRESS" --region "$REGION" --format="value(address)") && break
  sleep $((attempt * 5))
done
[ -n "$IP" ] || { echo "could not read the address of $ADDRESS" >&2; exit 1; }
ensure "compute instances describe "$VM" --zone "$ZONE"" \
  compute instances create "$VM" --zone "$ZONE" --machine-type "$MACHINE" \
       --image-family debian-13 --image-project debian-cloud \
       --boot-disk-size 20GB --boot-disk-type pd-balanced \
       --disk "name=$DATA_DISK,device-name=lorx-data,mode=rw,boot=no,auto-delete=no" \
       --address "$IP" --tags "$TAG" \
       --service-account "$SA" --scopes cloud-platform \
       --shielded-secure-boot --shielded-vtpm --shielded-integrity-monitoring \
       --metadata enable-oslogin=TRUE

echo "$VM is at $IP"
