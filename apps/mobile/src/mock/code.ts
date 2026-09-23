// TEMPORARY: the repository tree, copied from design-source/mobile/code.html.
// Replaced by the lorx-server git API (HAL-1455); delete this file with the swap.

export const FILES: Record<string, string> = {
    '.lorx/workflows/ci.yml': `name: ci
on: [push, change_request]

jobs:
  plan:
    runs-on: warm/ubuntu-24.04
    steps:
      - run: cargo metadata --format-version 1 > plan.json
  build:
    needs: plan
    runs-on: warm/ubuntu-24.04
    steps:
      - run: cargo build --workspace --locked
  lint:
    needs: plan
    steps:
      - run: cargo clippy --workspace -- -D warnings
  test:
    needs: build
    strategy:
      matrix:
        os: [linux, macos]
    runs-on: warm/\${{ matrix.os }}
    steps:
      - run: cargo nextest run --workspace
  e2e:
    needs: [test, lint]
    steps:
      - run: ./scripts/e2e.sh`,
    'crates/lorx-actions/src/planner.rs': `use crate::graph::{Graph, JobId};
use std::collections::HashSet;

/// Plans a workflow as a DAG: a job starts as soon as
/// everything it needs has finished.
pub struct Planner {
    graph: Graph,
    done: HashSet<JobId>,
    failed: HashSet<JobId>,
}

impl Planner {
    pub fn new(graph: Graph) -> Self {
        Self { graph, done: HashSet::new(), failed: HashSet::new() }
    }

    /// Jobs whose needs are all satisfied, in topological order.
    pub fn ready(&self) -> Vec<JobId> {
        self.graph
            .topo()
            .filter(|j| !self.done.contains(j))
            .filter(|j| self.graph.needs(*j).all(|n| self.done.contains(&n)))
            .collect()
    }

    pub fn finish(&mut self, job: JobId, ok: bool) {
        if ok {
            self.done.insert(job);
        } else {
            // cancel everything downstream of a failure
            self.failed.extend(self.graph.dependants(job));
        }
    }
}`,
    'crates/lorx-server/src/queue.rs': `use std::time::{Duration, Instant};
use crate::store::{JobId, Lease, Store};

pub struct Queue {
    store: Store,
}

impl Queue {
    /// Renew a runner's lease on a job. Runners call this at
    /// half the ttl so one missed heartbeat is survivable.
    pub fn renew_lease(&self, job: JobId, ttl: Duration) -> Result<Lease> {
        let now = Instant::now();
        let lease = self.store.lease(job)?;
        if lease.expires_at < now {
            return Err(Error::LeaseExpired { job, by: now - lease.expires_at });
        }
        self.store.extend(job, now + ttl)
    }
}`,
    'crates/lorx-runner/src/heartbeat.rs': `use std::time::Duration;
use tokio::time::interval;

// renew the lease at half its ttl so one missed beat is survivable
pub async fn heartbeat(client: Client, job: JobId, ttl: Duration) {
    let mut tick = interval(ttl / 2);
    loop {
        tick.tick().await;
        if let Err(e) = client.renew_lease(job, ttl).await {
            tracing::warn!(%job, error = %e, "lease renewal failed");
        }
    }
}`,
    'Cargo.toml': `[workspace]
resolver = "2"
members = ["crates/*"]

[workspace.package]
version = "0.9.0"
edition = "2021"
license = "Apache-2.0"

[workspace.dependencies]
tokio = { version = "1", features = ["full"] }
tracing = "0.1"`,
    'README.md': `# lorx

The forge: git hosting, change requests, actions
and a review engine. One binary.

## Run it

    bit clone lorx/lorx && cd lorx
    cargo run -p lorx-server -- --dev`,
    'flake.nix': `{
  description = "lorx";
  inputs.nixpkgs.url = "github:NixOS/nixpkgs/nixos-24.05";
  outputs = { self, nixpkgs }: {
    # dev shell with rust, cargo-nextest and bit
  };
}`,
};

/** Last commit per path: [message, age] */
export const COMMITS: Record<string, [string, string]> = { '.lorx': ['Run e2e after lint and test', '3d'], 'crates': ['Schedule ready jobs in topological order', '12m'], 'crates/lorx-actions': ['Schedule ready jobs in topological order', '12m'], 'crates/lorx-server': ['Return how late an expired lease was', '2d'], 'crates/lorx-runner': ['Heartbeat at half the ttl', '2d'], 'Cargo.toml': ['Bump to 0.9.0', '4d'], 'README.md': ['Document the dev server', '1w'], 'flake.nix': ['Pin nixpkgs 24.05', '3w'] };
