#!/usr/bin/env bash
# One-time, idempotent project setup for Lorx cloud runners (HAL-1707):
# - a custom role that can only look up, start, stop and set the metadata of instances, granted
#   to lorx-server's service account on instances named lorx-runner-* and nothing else;
# - firewall rules for machines tagged lorx-runner: no inbound traffic but SSH through IAP
#   (the default network otherwise lets SSH in from anywhere).
set -euo pipefail
PROJECT="${PROJECT:-vectorless-prod}"
ZONE="${ZONE:-europe-west1-b}"
# lorx-server runs in mbprep-selfhosted, a different project from its runners (HAL-5708).
SERVER_SA="${SERVER_SA:-lorx-vm@mbprep-selfhosted.iam.gserviceaccount.com}"
ROLE="projects/$PROJECT/roles/lorxRunnerStarter"

if ! gcloud iam roles describe lorxRunnerStarter --project "$PROJECT" >/dev/null 2>&1; then
  gcloud iam roles create lorxRunnerStarter --project "$PROJECT" \
    --title "Lorx runner starter" \
    --description "Lets lorx-server look up, start and stop its runner machines, and set their metadata (HAL-1707, HAL-1714)" \
    --permissions compute.instances.get,compute.instances.start,compute.instances.stop,compute.instances.setMetadata --stage GA
fi
# Keep the role's permissions as above when it already exists (older versions lacked stop and
# setMetadata, which lets lorx-server hand a new machine its registration token).
gcloud iam roles update lorxRunnerStarter --project "$PROJECT" --quiet \
  --permissions compute.instances.get,compute.instances.start,compute.instances.stop,compute.instances.setMetadata >/dev/null
gcloud projects add-iam-policy-binding "$PROJECT" --quiet \
  --member "serviceAccount:$SERVER_SA" --role "$ROLE" \
  --condition "expression=resource.name.startsWith(\"projects/$PROJECT/zones/$ZONE/instances/lorx-runner-\"),title=lorx-runner machines only" \
  >/dev/null

rule() { gcloud compute firewall-rules describe "$1" --project "$PROJECT" >/dev/null 2>&1; }
rule lorx-runner-allow-iap-ssh || gcloud compute firewall-rules create lorx-runner-allow-iap-ssh \
  --project "$PROJECT" --network default --direction INGRESS --priority 900 \
  --action ALLOW --rules tcp:22 --source-ranges 35.235.240.0/20 --target-tags lorx-runner
rule lorx-runner-deny-ingress || gcloud compute firewall-rules create lorx-runner-deny-ingress \
  --project "$PROJECT" --network default --direction INGRESS --priority 1000 \
  --action DENY --rules all --source-ranges 0.0.0.0/0 --target-tags lorx-runner
echo "Project $PROJECT is set up for Lorx runner machines."
