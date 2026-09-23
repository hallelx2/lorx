// TEMPORARY: ci #319 and ci #318 job logs, copied from design-source/mobile/run.html.
// Replaced by the lorx-server runs API and log stream (HAL-1455); delete this file with the swap.
// Lines use the design's term markup; render them with termLines().
export const JOB_SECONDS = [4, 38, 11, 42, 51, 18];

export const LOGS: Record<string, string[]> = {
    'plan': ['<span class="d">   Resolving</span> workflow ci.yml', '<span class="d">    Planning</span> 6 jobs, 3 stages', '<span class="d">       Ready</span> build, lint'],
    'build': ['<span class="d">    Restoring</span> cache warm/ubuntu-24.04@sha256:9f1c…', '<span class="d">   Compiling</span> lorx-core v0.9.0', '<span class="d">   Compiling</span> lorx-actions v0.9.0', '<span class="d">   Compiling</span> lorx-server v0.9.0', '<span class="d">   Compiling</span> lorx-runner v0.9.0', '<span class="d">    Finished</span> release profile in 36.8s'],
    'lint': ['<span class="d">    Checking</span> lorx-actions v0.9.0', '<span class="d">    Checking</span> lorx-server v0.9.0', '<span class="d">    Finished</span> 0 warnings'],
    'test (linux)': ['<span class="d">     Running</span> 212 tests across 9 binaries', '<span class="d">        PASS</span> planner::diamond', '<span class="d">        PASS</span> planner::failure_cancels_dependants', '<span class="d">        PASS</span> queue::lease_renews_under_load', '<span class="d">     Summary</span> 212 passed, 0 failed in 39.4s'],
    'test (macos)': ['<span class="d">     Running</span> 212 tests across 9 binaries', '<span class="d">        PASS</span> planner::diamond', '<span class="d">        PASS</span> queue::lease_renews_under_load', '<span class="d">     Summary</span> 212 passed, 0 failed in 48.9s'],
    'e2e': ['<span class="d">    Starting</span> lorx-server on :7070', '<span class="d">     Pushing</span> fixtures/hello over SSH', '<span class="d">     Running</span> 14 scenarios', '<span class="d">     Summary</span> 14 passed in 16.2s'],
  };

export const FAIL_LOG: string[] = ['<span class="d">     Running</span> 212 tests across 9 binaries', '<span class="d">        PASS</span> planner::diamond', '<span class="e">        FAIL</span> queue::lease_renews_under_load', '', '<span class="e">thread panicked</span> at crates/lorx-server/src/queue.rs:148', '  lease for job 7 expired 2.1s before renewal', '  (heartbeat every 15s, ttl 30s, gc pause 17.4s)', '', '<span class="d">     Summary</span> 211 passed, <span class="e">1 failed</span> in 30.0s', '<span class="e">       error</span> test failed, to rerun pass <span class="ok">--test queue</span>'];
