#!/usr/bin/env python3
"""Unit tests for the realistic CI benchmark harness. Stdlib only."""

from __future__ import annotations

import json
import os
import sys
import tempfile
import unittest
import xml.etree.ElementTree as ET

_SCRIPTS = os.path.dirname(os.path.abspath(__file__))
if _SCRIPTS not in sys.path:
    sys.path.insert(0, _SCRIPTS)

from realistic import core  # noqa: E402
from realistic import drivers  # noqa: E402
from realistic import provision  # noqa: E402
import bench_realistic  # noqa: E402


LOCK = {
    "workloads": [
        {
            "id": "flask",
            "language": "python",
            "url": "https://github.com/pallets/flask.git",
            "sha": "2c1b30d0503cfb064f1cb252e6614a06915a362a",
            "tag": "3.1.2",
            "matrix": ["3.11", "3.12"],
            "cache_paths": [".cache/pip"],
            "artifact": "dist/flask.whl",
        }
    ]
}


class SpecTests(unittest.TestCase):
    def test_load_lock_requires_sha_and_language(self) -> None:
        with self.assertRaises(ValueError):
            core.load_lock({"workloads": [{"id": "x", "language": "python"}]})
        loaded = core.load_lock(LOCK)
        self.assertEqual(loaded[0]["sha"], LOCK["workloads"][0]["sha"])
        self.assertEqual(len(loaded[0]["sha"]), 40)

    def test_shapes_are_pipeline_matrix_monorepo(self) -> None:
        spec = core.workload_spec(core.load_lock(LOCK)[0])
        self.assertEqual(set(spec["shapes"]), {"pipeline", "matrix", "monorepo"})
        pipeline = spec["shapes"]["pipeline"]
        names = [job["name"] for job in pipeline["jobs"]]
        self.assertEqual(names, ["lint", "test", "build"])
        self.assertEqual(pipeline["jobs"][1]["needs"], ["lint"])
        self.assertEqual(pipeline["jobs"][2]["needs"], ["test"])
        matrix = spec["shapes"]["matrix"]["jobs"][0]
        self.assertEqual(matrix["matrix"]["version"], ["3.11", "3.12"])
        mono = spec["shapes"]["monorepo"]
        paths = {job["name"]: job.get("paths") for job in mono["jobs"]}
        self.assertEqual(paths["app"], ["vendor/**"])
        self.assertEqual(paths["sidecar"], ["sidecar/**"])


class TranslateTests(unittest.TestCase):
    def setUp(self) -> None:
        self.spec = core.workload_spec(core.load_lock(LOCK)[0])

    def test_lorx_pipeline_uses_needs_and_cache(self) -> None:
        text = core.translate(self.spec, "pipeline", "lorx")
        self.assertIn("lint:", text)
        self.assertIn("needs: [lint]", text)
        self.assertIn("needs: [test]", text)
        self.assertIn("cache:", text)
        self.assertIn(".cache/pip", text)
        self.assertNotIn("jobs:", text)
        self.assertNotIn("on:", text)

    def test_github_pipeline_has_jobs_and_needs(self) -> None:
        text = core.translate(self.spec, "pipeline", "github")
        self.assertIn("jobs:", text)
        self.assertIn("needs: [lint]", text)
        self.assertIn("workflow_dispatch", text)
        self.assertIn(".bench/run-job.sh", text)
        self.assertIn("uses: actions/cache@v4", text)
        self.assertIn(".cache/pip", text)
        self.assertIn("hashFiles('.bench/run-job.sh')", text)

    def test_act_pipeline_uses_actions_cache(self) -> None:
        text = core.translate(self.spec, "pipeline", "act")
        self.assertIn("uses: actions/cache@v4", text)
        self.assertIn("actions/checkout@v4", text)
        self.assertIn(".cache/pip", text)

    def test_forgejo_pipeline_uses_forgejo_cache_action(self) -> None:
        text = core.translate(self.spec, "pipeline", "forgejo")
        self.assertIn("https://data.forgejo.org/actions/cache@v4", text)
        self.assertIn(".cache/pip", text)

    def test_gitlab_uses_stages_and_needs(self) -> None:
        text = core.translate(self.spec, "pipeline", "gitlab")
        self.assertIn("stages:", text)
        self.assertIn("needs:", text)
        self.assertIn("lint:", text)
        self.assertIn("cache:", text)
        self.assertIn(".cache/pip", text)
        self.assertIn("key: flask-python", text)

    def test_woodpecker_uses_depends_on(self) -> None:
        text = core.translate(self.spec, "pipeline", "woodpecker")
        self.assertIn("depends_on:", text)
        self.assertIn("lint", text)
        self.assertIn(core.WOODPECKER_HOST_CACHE, text)
        self.assertIn(".cache/pip", text)

    def test_lock_cache_paths_are_idiomatic(self) -> None:
        lock_path = os.path.join(
            os.path.dirname(_SCRIPTS),
            "benches",
            "compare",
            "realistic",
            "lock.json",
        )
        by_id = {w["id"]: w for w in core.load_lock(lock_path)}
        self.assertEqual(by_id["ripgrep"]["cache_paths"], [".cache/cargo", "vendor/target"])
        self.assertEqual(by_id["express"]["cache_paths"], [".cache/npm"])
        self.assertEqual(by_id["flask"]["cache_paths"], [".cache/pip"])
        self.assertEqual(
            by_id["cobra"]["cache_paths"],
            ["vendor/.gocache", "vendor/.gomodcache"],
        )

    def test_cache_restore_seen(self) -> None:
        self.assertTrue(core.cache_restore_seen("Cache restored from key: Linux-flask-python-abc"))
        self.assertFalse(core.cache_restore_seen("Cache not found for input keys"))

    def test_matrix_expands_on_github_and_lorx(self) -> None:
        lorx = core.translate(self.spec, "matrix", "lorx")
        github = core.translate(self.spec, "matrix", "github")
        self.assertIn("version: [3.11, 3.12]", lorx)
        self.assertIn("version:", github)
        self.assertIn("3.11", github)
        self.assertIn("3.12", github)

    def test_monorepo_paths_are_emitted(self) -> None:
        lorx = core.translate(self.spec, "monorepo", "lorx")
        github = core.translate(self.spec, "monorepo", "github")
        gitlab = core.translate(self.spec, "monorepo", "gitlab")
        woodpecker = core.translate(self.spec, "monorepo", "woodpecker")
        self.assertIn("paths: [vendor/**]", lorx)
        self.assertIn("paths: [sidecar/**]", lorx)
        self.assertIn("vendor/**", github)
        self.assertIn("changes:", gitlab)
        self.assertIn("path:", woodpecker)

    def test_unknown_platform_raises(self) -> None:
        with self.assertRaises(ValueError):
            core.translate(self.spec, "pipeline", "jenkins")


VERIFY_OK = (
    "LORX_BENCH_VERIFY job=test phase=test sha=aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa "
    "exit=0 tests_passed=488 tests_failed=0 tests_skipped=2 "
    "artifact_sha256=bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb skipped=0\n"
)


class ParseTests(unittest.TestCase):
    def test_parse_verify_line(self) -> None:
        rec = core.parse_verify_line(VERIFY_OK)
        self.assertIsNotNone(rec)
        assert rec is not None
        self.assertEqual(rec["job"], "test")
        self.assertEqual(rec["tests_passed"], 488)
        self.assertEqual(rec["exit"], 0)
        self.assertEqual(rec["sha"], "a" * 40)

    def test_parse_pytest_counts(self) -> None:
        text = "488 passed, 2 skipped in 3.04s\n"
        counts = core.parse_test_counts(text, "python")
        self.assertEqual(counts["passed"], 488)
        self.assertEqual(counts["skipped"], 2)
        self.assertEqual(counts["failed"], 0)

    def test_parse_mocha_counts(self) -> None:
        text = "  123 passing (2s)\n  1 pending\n"
        counts = core.parse_test_counts(text, "node")
        self.assertEqual(counts["passed"], 123)
        self.assertEqual(counts["skipped"], 1)

    def test_parse_cargo_counts(self) -> None:
        text = "test result: ok. 80 passed; 0 failed; 1 ignored; 0 measured; 0 filtered out\n"
        counts = core.parse_test_counts(text, "rust")
        self.assertEqual(counts["passed"], 80)
        self.assertEqual(counts["skipped"], 1)

    def test_parse_nextest_counts(self) -> None:
        text = "     Summary [   1.234s] 80 tests run: 80 passed, 1 skipped\n"
        counts = core.parse_test_counts(text, "rust")
        self.assertEqual(counts["passed"], 80)
        self.assertEqual(counts["skipped"], 1)

    def test_parse_go_counts(self) -> None:
        text = '{"Action":"pass","Test":"TestFoo"}\n{"Action":"pass","Test":"TestBar"}\n{"Action":"skip","Test":"TestBaz"}\n'
        counts = core.parse_test_counts(text, "go")
        self.assertEqual(counts["passed"], 2)
        self.assertEqual(counts["skipped"], 1)

    def test_missing_counts_are_zero(self) -> None:
        counts = core.parse_test_counts("nothing here", "python")
        self.assertEqual(counts["passed"], 0)


class VerifyTests(unittest.TestCase):
    def test_matching_records_pass(self) -> None:
        rec = core.parse_verify_line(VERIFY_OK)
        assert rec is not None
        core.verify_sample(
            sha="a" * 40,
            records=[rec],
            expected_jobs=["test"],
            job_status={"test": "passed"},
        )

    def test_sha_mismatch_fails(self) -> None:
        rec = core.parse_verify_line(VERIFY_OK)
        assert rec is not None
        with self.assertRaises(core.VerifyError) as ctx:
            core.verify_sample(
                sha="c" * 40,
                records=[rec],
                expected_jobs=["test"],
                job_status={"test": "passed"},
            )
        self.assertIn("SHA", str(ctx.exception))

    def test_missing_verify_line_fails_loudly(self) -> None:
        with self.assertRaises(core.VerifyError) as ctx:
            core.verify_sample(
                sha="a" * 40,
                records=[],
                expected_jobs=["test"],
                job_status={"test": "passed"},
            )
        self.assertIn("missing", str(ctx.exception).lower())

    def test_cached_skip_without_proof_fails_loudly(self) -> None:
        with self.assertRaises(core.VerifyError) as ctx:
            core.verify_sample(
                sha="a" * 40,
                records=[],
                expected_jobs=["test"],
                job_status={"test": "cached"},
            )
        msg = str(ctx.exception).lower()
        self.assertTrue("cache" in msg or "skip" in msg)

    def test_zero_tests_fails(self) -> None:
        line = VERIFY_OK.replace("tests_passed=488", "tests_passed=0")
        rec = core.parse_verify_line(line)
        assert rec is not None
        with self.assertRaises(core.VerifyError):
            core.verify_sample(
                sha="a" * 40,
                records=[rec],
                expected_jobs=["test"],
                job_status={"test": "passed"},
            )

    def test_nonzero_exit_fails(self) -> None:
        line = VERIFY_OK.replace("exit=0", "exit=1")
        rec = core.parse_verify_line(line)
        assert rec is not None
        with self.assertRaises(core.VerifyError):
            core.verify_sample(
                sha="a" * 40,
                records=[rec],
                expected_jobs=["test"],
                job_status={"test": "failed"},
            )

    def test_cross_system_hash_mismatch_fails(self) -> None:
        a = core.parse_verify_line(VERIFY_OK)
        b_line = VERIFY_OK.replace("b" * 64, "c" * 64)
        b = core.parse_verify_line(b_line)
        assert a is not None and b is not None
        with self.assertRaises(core.VerifyError) as ctx:
            core.verify_across_systems(
                {
                    "lorx-local": [a],
                    "act": [b],
                }
            )
        self.assertIn("hash", str(ctx.exception).lower())

    def test_cross_system_matching_hashes_pass(self) -> None:
        a = core.parse_verify_line(VERIFY_OK)
        b = core.parse_verify_line(VERIFY_OK)
        assert a is not None and b is not None
        core.verify_across_systems({"lorx-local": [a], "act": [b]})

    def test_cross_system_allows_path_skipped_app_on_one_side(self) -> None:
        sidecar = core.parse_verify_line(
            VERIFY_OK.replace("job=test", "job=sidecar").replace("phase=test", "phase=sidecar")
        )
        app = core.parse_verify_line(
            VERIFY_OK.replace("job=test", "job=app").replace("phase=test", "phase=build")
        )
        assert sidecar is not None and app is not None
        core.verify_across_systems(
            {"lorx-local": [sidecar], "act": [sidecar, app]},
            allowed_one_sided=["app"],
        )
        with self.assertRaises(core.VerifyError):
            core.verify_across_systems({"lorx-local": [sidecar], "act": [sidecar, app]})

    def test_warm_monorepo_requires_app_when_the_platform_has_no_path_filter(self) -> None:
        spec = core.workload_spec(
            {
                "id": "flask",
                "language": "python",
                "url": "https://github.com/pallets/flask.git",
                "sha": "2c1b30d0503cfb064f1cb252e6614a06915a362a",
                "matrix": ["3.11", "3.12"],
                "cache_paths": [".cache/pip"],
                "artifact": "dist/flask.whl",
            }
        )
        lorx_jobs, lorx_skips = bench_realistic.expected_jobs(
            spec, "monorepo", "warm", "lorx-local"
        )
        act_jobs, act_skips = bench_realistic.expected_jobs(
            spec, "monorepo", "warm", "act"
        )
        self.assertEqual(lorx_jobs, ["sidecar"])
        self.assertEqual(lorx_skips, ["app"])
        self.assertEqual(act_jobs, ["app", "sidecar"])
        self.assertEqual(act_skips, [])

    def test_cross_system_distinct_commit_shas_are_ok(self) -> None:
        # Each platform pushes into its own repository, so nonce commits differ.
        # The sample verifier already requires the job SHA to match that push.
        a = core.parse_verify_line(VERIFY_OK)
        b_line = VERIFY_OK.replace("a" * 40, "c" * 40)
        b = core.parse_verify_line(b_line)
        assert a is not None and b is not None
        core.verify_across_systems({"lorx-local": [a], "act": [b]})

    def test_path_skipped_job_is_allowed_when_marked(self) -> None:
        rec = core.parse_verify_line(
            VERIFY_OK.replace("job=test", "job=sidecar").replace("phase=test", "phase=sidecar")
        )
        assert rec is not None
        core.verify_sample(
            sha="a" * 40,
            records=[rec],
            expected_jobs=["sidecar"],
            job_status={"app": "skipped", "sidecar": "passed"},
            allowed_skips=["app"],
        )


class StatsTests(unittest.TestCase):
    def test_percentile_nearest_rank(self) -> None:
        samples = [float(i) for i in range(1, 101)]
        self.assertEqual(core.percentile(samples, 50), 50.0)
        self.assertEqual(core.percentile(samples, 95), 95.0)

    def test_summarize_wall(self) -> None:
        stats = core.summarize([10.0, 20.0, 30.0, 40.0])
        self.assertEqual(stats["n"], 4.0)
        self.assertEqual(stats["p50"], 20.0)
        self.assertEqual(stats["min"], 10.0)
        self.assertEqual(stats["max"], 40.0)

    def test_cost_uses_price_table(self) -> None:
        # 3_600_000 ms = 1 hour. Price 0.20 USD/h → 0.20.
        self.assertAlmostEqual(core.cost_usd(3_600_000, 0.20), 0.20)
        self.assertAlmostEqual(core.cost_usd(1_800_000, 0.20), 0.10)

    def test_cost_omitted_when_price_missing(self) -> None:
        self.assertIsNone(core.cost_usd(1000.0, None))
        table = {"hourly_usd": {"lorx-local": None}}
        self.assertIsNone(core.price_for(table, "lorx-local"))

    def test_refuse_production_lorx(self) -> None:
        with self.assertRaises(ValueError):
            core.refuse_production_url("https://git.lorx.space")
        core.refuse_production_url("http://127.0.0.1:4040")


class ReportTests(unittest.TestCase):
    def test_markdown_and_svg(self) -> None:
        report = {
            "schema": "lorx.bench.realistic.v1",
            "timestamp": "20261229T000000Z",
            "machine": {
                "hostname": "bench",
                "cpu": "Test",
                "cores": 4,
                "ram_bytes": 8 * 1024 ** 3,
                "kernel": "6.12.0",
            },
            "runs": 2,
            "systems": ["lorx-local"],
            "workloads": ["flask"],
            "shapes": ["pipeline"],
            "results": {
                "lorx-local": {
                    "flask/pipeline/cold": {
                        "failures": 0,
                        "wall_ms": core.summarize([1000.0, 1100.0]),
                        "cost_usd": None,
                    }
                }
            },
        }
        md = core.render_markdown(report)
        self.assertIn("lorx-local", md)
        self.assertIn("flask/pipeline/cold", md)
        self.assertIn("p50", md)
        svg = core.render_svg(report)
        root = ET.fromstring(svg)
        self.assertTrue(root.tag.endswith("svg"))
        with tempfile.TemporaryDirectory() as tmp:
            paths = core.write_artifacts(report, tmp, "20261229T000000Z")
            with open(paths["json"], encoding="utf-8") as f:
                loaded = json.load(f)
            self.assertEqual(loaded["schema"], "lorx.bench.realistic.v1")
            self.assertTrue(os.path.isfile(paths["markdown"]))
            self.assertTrue(os.path.isfile(paths["svg"]))


class HarnessControlTests(unittest.TestCase):
    def test_debian_13_uses_docker_compose_package(self) -> None:
        self.assertEqual(
            provision.compose_package({"ID": "debian", "VERSION_ID": "13"}),
            "docker-compose",
        )
        self.assertEqual(
            provision.compose_package({"ID": "ubuntu", "VERSION_ID": "24.04"}),
            "docker-compose-v2",
        )

    def test_version_print_uses_go_version(self) -> None:
        with open(provision.__file__, encoding="utf-8") as f:
            text = f.read()
        self.assertIn('["go", "version"]', text)
        self.assertNotIn('["go", "-version"]', text)

    def test_lorx_push_replaces_main(self) -> None:
        path = os.path.join(_SCRIPTS, "realistic", "drivers.py")
        with open(path, encoding="utf-8") as f:
            text = f.read()
        self.assertIn('["push", "-q", "-f", "-u", "origin", "HEAD:main"]', text)

    def test_rust_job_pins_toolchain_and_components(self) -> None:
        path = os.path.join(
            os.path.dirname(_SCRIPTS),
            "benches",
            "compare",
            "realistic",
            "ci",
            "run-job.sh",
        )
        with open(path, encoding="utf-8") as f:
            text = f.read()
        self.assertIn("RUST_PIN", text)
        self.assertIn("1.85.0", text)
        self.assertIn("rustfmt", text)
        self.assertIn("clippy", text)
        self.assertIn("cargo_rust fmt", text)
        self.assertIn("TMPDIR=", text)
        self.assertIn("CARGO_TARGET_DIR=", text)
        self.assertIn("VERSION:-host", text)
        self.assertIn("lorx-bench-job-", text)
        self.assertNotIn('.bench/job-', text)
        self.assertIn("path segment is hidden", text)
        self.assertIn("chmod -R u+w", text)
        self.assertIn("--remap-path-prefix=", text)
        self.assertIn("cargo_rust test --workspace", text)
        self.assertNotIn("nextest run", text)
        self.assertIn('go build -trimpath -o "$DIST/cobra.a" .', text)
        self.assertNotIn('go build -trimpath -o "$DIST/cobra.a" ./...', text)
        self.assertIn("! -path './.gomodcache/*'", text)
        self.assertNotIn('gofmt -l .', text)
        self.assertIn("npm install", text)
        self.assertIn("package-lock.json", text)

    def test_matrix_cache_paths_are_per_version(self) -> None:
        spec = core.workload_spec(
            {
                "id": "ripgrep",
                "language": "rust",
                "url": "https://github.com/BurntSushi/ripgrep.git",
                "sha": "4649aa9700619f94cf9c66876e9549d83420e16c",
                "matrix": ["1.83.0", "1.85.0"],
                "cache_paths": [".cache/cargo", "vendor/target"],
            }
        )
        github = core.translate(spec, "matrix", "github")
        woodpecker = core.translate(spec, "matrix", "woodpecker")
        gitlab = core.translate(spec, "matrix", "gitlab")
        self.assertIn("vendor/target/${{ matrix.version }}", github)
        self.assertIn(".cache/cargo/${{ matrix.version }}", github)
        self.assertIn("/var/tmp/lorx-realistic-woodpecker-cache/vendor/target/1.85.0", woodpecker)
        self.assertIn("key: ripgrep-rust-$VERSION", gitlab)

    def test_completed_cell_can_be_resumed(self) -> None:
        block = {
            "failures": 0,
            "samples": [{"ok": True}, {"ok": True}],
        }
        self.assertTrue(bench_realistic.cell_complete(block, 2))
        self.assertFalse(bench_realistic.cell_complete(block, 3))
        failed = {"failures": 1, "samples": [{"ok": False}]}
        self.assertFalse(bench_realistic.cell_complete(failed, 1))

    def test_cold_path_touch_changes_with_the_cell(self) -> None:
        from realistic import drivers

        with tempfile.TemporaryDirectory() as tmp:
            os.makedirs(os.path.join(tmp, "vendor"))
            os.makedirs(os.path.join(tmp, "sidecar"))
            drivers.touch_cold_paths(tmp, "ripgrep/matrix/0")
            with open(os.path.join(tmp, "vendor", ".bench-cell"), encoding="utf-8") as f:
                first = f.read()
            drivers.touch_cold_paths(tmp, "ripgrep/monorepo/0")
            with open(os.path.join(tmp, "vendor", ".bench-cell"), encoding="utf-8") as f:
                second = f.read()
            with open(os.path.join(tmp, "sidecar", "VERSION"), encoding="utf-8") as f:
                sidecar = f.read()
        self.assertNotEqual(first, second)
        self.assertIn("ripgrep/monorepo/0", sidecar)

    def test_preflight_summary_lists_failed_cells(self) -> None:
        report = {
            "results": {
                "act": {
                    "ripgrep/pipeline/cold": {
                        "failures": 1,
                        "samples": [{"ok": False, "error": "job test ended failed"}],
                    }
                }
            }
        }
        lines = bench_realistic.preflight_failures(report)
        self.assertEqual(lines, ["act ripgrep/pipeline/cold: job test ended failed"])


class ProvisionWorkaroundTests(unittest.TestCase):
    MOUNTS = "\n".join(
        [
            "proc /proc proc rw 0 0",
            "/dev/sda1 / ext4 rw 0 0",
            "tmpfs /tmp tmpfs rw 0 0",
            "tmpfs /dev/shm tmpfs rw 0 0",
            "",
        ]
    )

    def _mounts(self, tmp: str, text: str | None = None) -> str:
        path = os.path.join(tmp, "mounts")
        with open(path, "w", encoding="utf-8") as f:
            f.write(self.MOUNTS if text is None else text)
        return path

    def test_provision_installs_git_lfs(self) -> None:
        with open(provision.__file__, encoding="utf-8") as f:
            text = f.read()
        self.assertIn('"git-lfs",', text)

    def test_mount_fs_type_uses_longest_matching_mount(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            mounts = self._mounts(tmp)
            self.assertEqual(core.mount_fs_type("/tmp", mounts), "tmpfs")
            self.assertEqual(core.mount_fs_type("/tmp/job", mounts), "tmpfs")
            self.assertEqual(core.mount_fs_type("/var/tmp", mounts), "ext4")
            self.assertEqual(core.mount_fs_type("/tmpfoo", mounts), "ext4")

    def test_job_temp_base_moves_off_ram_backed_tmp(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            mounts = self._mounts(tmp)
            disk = "/srv/disk-tmp"
            self.assertEqual(
                core.default_job_temp_base(
                    env={}, tmp="/tmp", disk_bases=[disk], mounts_path=mounts
                ),
                disk,
            )
            self.assertEqual(
                core.default_job_temp_base(
                    env={"TMPDIR_BASE": "/custom"},
                    tmp="/tmp",
                    disk_bases=[disk],
                    mounts_path=mounts,
                ),
                "/custom",
            )
            on_disk = self._mounts(tmp, "/dev/sda1 / ext4 rw 0 0\n")
            self.assertEqual(
                core.default_job_temp_base(
                    env={}, tmp="/tmp", disk_bases=[disk], mounts_path=on_disk
                ),
                "/tmp",
            )

    def test_job_temp_base_default_has_no_hidden_segment(self) -> None:
        # Regression: ~/.cache/lorx-bench-tmp made Express sendFile return 404
        # in matrix jobs; mocha then never exited and the Lorx run hung.
        with tempfile.TemporaryDirectory() as tmp:
            mounts = self._mounts(tmp)
            base = core.default_job_temp_base(env={}, tmp="/tmp", mounts_path=mounts)
            self.assertNotEqual(base, "/tmp")
            self.assertFalse(core.has_hidden_segment(base), base)
            self.assertNotIn("/.cache/", base + "/")
            hidden = "/home/u/.cache/lorx-bench-tmp"
            visible = "/home/u/lorx-bench-tmp"
            self.assertEqual(
                core.default_job_temp_base(
                    env={},
                    tmp="/tmp",
                    disk_bases=[hidden, visible],
                    mounts_path=mounts,
                ),
                visible,
            )
            # A candidate on a RAM disk (here /dev/shm) is skipped too.
            self.assertEqual(
                core.default_job_temp_base(
                    env={},
                    tmp="/tmp",
                    disk_bases=["/dev/shm/lorx-bench-tmp", visible],
                    mounts_path=mounts,
                ),
                visible,
            )

    def test_has_hidden_segment(self) -> None:
        self.assertTrue(core.has_hidden_segment("/home/box/.cache/lorx-bench-tmp"))
        self.assertTrue(core.has_hidden_segment("/repo/.bench/job"))
        self.assertFalse(core.has_hidden_segment("/var/tmp/lorx-bench-tmp"))
        self.assertFalse(core.has_hidden_segment("/home/box/lorx-bench-tmp"))
        self.assertFalse(core.has_hidden_segment("./rel/../path"))

    def test_sweep_removes_only_stale_job_temp_dirs(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            names = {
                "lorx-bench-test-3.11-123": 600,
                "lorx-bench-job-lint-456": 600,
                "lorx-bench-lint-host-789": 10,
                "lorx-bench-realistic-abc": 600,
                "other-dir": 600,
            }
            now = 1_000_000.0
            for name, age in names.items():
                path = os.path.join(tmp, name)
                os.makedirs(path)
                os.utime(path, (now - age, now - age))
            removed = core.sweep_job_temps([tmp, tmp, ""], min_age_s=180, now=now)
            self.assertEqual(
                sorted(os.path.basename(p) for p in removed),
                ["lorx-bench-job-lint-456", "lorx-bench-test-3.11-123"],
            )
            self.assertEqual(
                sorted(os.listdir(tmp)),
                ["lorx-bench-lint-host-789", "lorx-bench-realistic-abc", "other-dir"],
            )

    def test_gitlab_setup_unprotects_main(self) -> None:
        path = os.path.join(_SCRIPTS, "realistic", "drivers.py")
        with open(path, encoding="utf-8") as f:
            text = f.read()
        self.assertGreaterEqual(text.count("self.allow_force_push_main()"), 2)
        self.assertTrue(hasattr(drivers.GitLabDriver, "allow_force_push_main"))

    def test_gitlab_unprotect_calls_api(self) -> None:
        calls: list[tuple[str, str]] = []

        def fake(method: str, url: str, body=None, headers=None, timeout=60.0):
            calls.append((method, url))
            if method == "GET":
                return [{"name": "main"}]
            return None

        driver = drivers.GitLabDriver.__new__(drivers.GitLabDriver)
        driver.url = "http://127.0.0.1:8929"
        driver.token = "t"
        driver.project_id = 7
        original = drivers.http_json
        drivers.http_json = fake
        try:
            driver.allow_force_push_main()
        finally:
            drivers.http_json = original
        self.assertIn(
            ("PUT", "http://127.0.0.1:8929/api/v4/application/settings?default_branch_protection=0"),
            calls,
        )
        self.assertIn(
            ("DELETE", "http://127.0.0.1:8929/api/v4/projects/7/protected_branches/main"),
            calls,
        )


class WoodpeckerCacheIsolationTests(unittest.TestCase):
    def setUp(self) -> None:
        lock_path = os.path.join(
            os.path.dirname(_SCRIPTS), "benches", "compare", "realistic", "lock.json"
        )
        by_id = {w["id"]: w for w in core.load_lock(lock_path)}
        self.spec = core.workload_spec(by_id["ripgrep"])

    def test_jobs_never_link_the_shared_host_cache(self) -> None:
        for shape in ("pipeline", "matrix", "monorepo"):
            text = core.translate(self.spec, shape, "woodpecker")
            for line in text.splitlines():
                if " ln -s " in line or line.strip().startswith("- ln -s"):
                    self.assertNotIn(core.WOODPECKER_HOST_CACHE + "/", line, shape)
                    self.assertIn("$LORX_JOB_CACHE_", line, shape)
            self.assertIn("mktemp -d " + core.WOODPECKER_JOB_CACHES, text)

    def test_cache_saved_after_job_command_under_lock(self) -> None:
        text = core.translate(self.spec, "pipeline", "woodpecker")
        lines = text.splitlines()
        cmd_idx = [i for i, l in enumerate(lines) if "run-job.sh" in l]
        self.assertTrue(cmd_idx)
        for i in cmd_idx:
            after = []
            for l in lines[i + 1 :]:
                if l.startswith("  - name:"):
                    break
                after.append(l)
            if after:
                self.assertTrue(
                    all("flock " in l and 'cp -a' in l and 'mv "$1.new" "$1"' in l for l in after)
                )

    def test_concurrent_jobs_get_private_copies(self) -> None:
        import shutil
        import subprocess

        if not shutil.which("flock"):
            self.skipTest("flock not installed")
        with tempfile.TemporaryDirectory() as tmp:
            host = os.path.join(tmp, "host")
            orig_host, orig_jobs = core.WOODPECKER_HOST_CACHE, core.WOODPECKER_JOB_CACHES
            core.WOODPECKER_HOST_CACHE, core.WOODPECKER_JOB_CACHES = host, host + ".jobs"
            try:
                os.makedirs(os.path.join(host, "vendor/target"))
                with open(os.path.join(host, "vendor/target/seed"), "w") as f:
                    f.write("seed")
                os.makedirs(host + ".jobs")
                scripts = []
                for name in ("a", "b"):
                    ws = os.path.join(tmp, name)
                    os.makedirs(ws)
                    cmds = core.woodpecker_cache_restore(0, host + "/vendor/target", "vendor/target")
                    cmds.append("test -f vendor/target/seed")
                    cmds.append(f"echo {name} > vendor/target/{name}")
                    cmds.append("sleep 0.2")
                    cmds.append(f"test ! -e vendor/target/{'b' if name == 'a' else 'a'}")
                    cmds.extend(core.woodpecker_cache_save(0, host + "/vendor/target"))
                    scripts.append((ws, "set -e\n" + "\n".join(cmds) + "\n"))
                procs = [
                    subprocess.Popen(["bash", "-c", s], cwd=ws) for ws, s in scripts
                ]
                self.assertEqual([p.wait(timeout=30) for p in procs], [0, 0])
                saved = sorted(os.listdir(os.path.join(host, "vendor/target")))
                self.assertIn("seed", saved)
                self.assertEqual(len(set(saved) & {"a", "b"}), 1)
                # Job dirs stay valid for other steps sharing the workspace.
                for ws, _ in scripts:
                    self.assertTrue(os.path.isdir(os.path.join(ws, "vendor/target")))
                self.assertEqual(len(os.listdir(host + ".jobs")), 2)
            finally:
                core.WOODPECKER_HOST_CACHE, core.WOODPECKER_JOB_CACHES = orig_host, orig_jobs


class ForgejoQuiesceTests(unittest.TestCase):
    def test_disables_actions_and_stops_runner(self) -> None:
        from unittest import mock

        d = drivers.ForgejoDriver(tempfile.mkdtemp(), "/nonexistent")
        d.token = "t"
        calls = []
        stopped = []
        d.children.stop = lambda: stopped.append(True)  # type: ignore[method-assign]
        with mock.patch.object(
            drivers, "http_json", side_effect=lambda *a, **k: calls.append((a, k)) or {}
        ):
            d.quiesce_for_woodpecker()
        self.assertEqual(calls[0][0][0], "PATCH")
        self.assertTrue(calls[0][0][1].endswith("/api/v1/repos/bench/realistic"))
        self.assertEqual(calls[0][0][2], {"has_actions": False})
        self.assertEqual(stopped, [True])


class LorxLocalDataDirTests(unittest.TestCase):
    def setUp(self) -> None:
        import shutil
        from contextlib import ExitStack
        from types import SimpleNamespace
        from unittest import mock

        self.tmp = tempfile.TemporaryDirectory()
        self.addCleanup(self.tmp.cleanup)
        self.base = os.path.realpath(self.tmp.name)
        self.work = os.path.join(self.base, "work")
        os.makedirs(self.work)
        self.free: dict[str, int] = {}
        self.memory: set[str] = set()
        self.devices: dict[str, int] = {}
        self.candidates: list[str] = []
        self.patches = ExitStack()
        self.addCleanup(self.patches.close)
        for patch in (
            mock.patch.object(
                bench_realistic.shutil,
                "disk_usage",
                side_effect=lambda path: SimpleNamespace(
                    free=self.free.get(path, 57 * 1024**3)
                ),
            ),
            mock.patch.object(
                core,
                "mount_fs_type",
                side_effect=lambda path: "tmpfs" if path in self.memory else "ext4",
            ),
            mock.patch.object(core, "has_hidden_segment", return_value=False),
            mock.patch.object(
                bench_realistic, "_device", side_effect=lambda path: self.devices.get(path, 1)
            ),
            mock.patch.object(
                bench_realistic, "_lorx_disk_candidates", side_effect=lambda: self.candidates
            ),
        ):
            self.patches.enter_context(patch)
        self.shutil = shutil
        import contextlib
        import io

        self.patches.enter_context(contextlib.redirect_stderr(io.StringIO()))
        self.patches.enter_context(contextlib.redirect_stdout(io.StringIO()))

    def disk(self, name: str) -> str:
        path = os.path.join(self.base, name)
        os.makedirs(path)
        self.candidates.append(path)
        return path

    def test_lorx_local_uses_private_root_disk_directory(self) -> None:
        disk = self.disk("disk")
        args = bench_realistic.parse_args([])
        d = bench_realistic.build_driver("lorx-local", args, self.work, {})
        assert isinstance(d, drivers.LorxDriver)
        self.addCleanup(self.shutil.rmtree, d.work, True)
        self.assertEqual(os.path.dirname(d.work), disk)
        self.assertEqual(os.readlink(os.path.join(self.work, "lorx-local")), d.work)
        self.assertEqual(os.stat(d.work).st_mode & 0o777, 0o700)

        other = bench_realistic.build_driver("act", args, self.work, {})
        assert isinstance(other, drivers.ActDriver)
        self.assertEqual(other.work, os.path.join(self.work, "act"))

    def test_skips_unsuitable_locations(self) -> None:
        memory = self.disk("memory")
        small = self.disk("small")
        other = self.disk("other")
        good = self.disk("good")
        self.memory.add(memory)
        self.free[small] = 15 * 1024**3
        self.devices[other] = 2
        path = bench_realistic.make_lorx_local_work()
        self.addCleanup(self.shutil.rmtree, path, True)
        self.assertEqual(os.path.dirname(path), good)

        self.candidates.remove(good)
        with self.assertRaisesRegex(RuntimeError, "no root-disk directory"):
            bench_realistic.make_lorx_local_work()

    def test_matrix_cleanup_saves_log_and_removes_lorx_data(self) -> None:
        from unittest import mock

        for fail in (False, True):
            with self.subTest(fail=fail):
                disk = self.disk("fail" if fail else "success")
                self.candidates[:] = [disk]
                out = os.path.join(self.base, "out-fail" if fail else "out-success")
                args = bench_realistic.parse_args(
                    ["--runs", "1", "--keep-going", "--output-dir", out]
                )
                seen: list[str] = []

                def setup(d: drivers.LorxDriver) -> None:
                    seen.append(d.work)
                    with open(os.path.join(d.work, "runner.log"), "w") as f:
                        f.write("runner started" + chr(10))
                    if fail:
                        raise RuntimeError("setup stopped")

                def run() -> None:
                    bench_realistic.execute_matrix(
                        args,
                        systems=["lorx-local"],
                        wanted=["flask"],
                        shapes=["pipeline"],
                        by_id={"flask": LOCK["workloads"][0]},
                        prices={},
                        cache_states=("cold",),
                        stamp="test",
                        label="measure",
                    )

                with mock.patch.object(drivers, "fetch_sha"), mock.patch.object(
                    drivers.LorxDriver, "setup", setup
                ), mock.patch.object(drivers, "layout_repo"), mock.patch.object(
                    bench_realistic, "build_report", return_value={}
                ), mock.patch.object(
                    bench_realistic, "flush_report", return_value={
                        "json": "", "markdown": "", "svg": "", "chart": ""
                    }
                ), mock.patch("bench_e2e.git"), mock.patch.object(
                    drivers, "git_commit_all", return_value="sha"
                ), mock.patch.object(core, "sweep_job_temps", return_value=[]), mock.patch.object(
                    drivers.LorxDriver, "run_workflow", side_effect=RuntimeError("stopped")
                ):
                    if fail:
                        with self.assertRaisesRegex(RuntimeError, "setup stopped"):
                            run()
                    else:
                        run()
                self.assertEqual(len(seen), 1)
                self.assertFalse(os.path.exists(seen[0]))
                with open(os.path.join(out, "lorx-local-runner.log")) as f:
                    self.assertEqual(f.read(), "runner started" + chr(10))



class WoodpeckerDatabaseTests(unittest.TestCase):
    def test_wal_database_stays_on_existing_volume(self) -> None:
        from urllib.parse import parse_qs

        path = os.path.join(
            os.path.dirname(_SCRIPTS),
            "benches", "compare", "realistic", "compose", "woodpecker.yml",
        )
        driver = drivers.WoodpeckerDriver(
            "/unused", os.path.dirname(os.path.dirname(path)), None
        )
        self.assertEqual(os.path.abspath(driver.compose), path)
        with open(path, encoding="utf-8") as f:
            lines = [line.strip() for line in f]
        values = [
            line.split(":", 1)[1].strip().strip('"')
            for line in lines
            if line.startswith("WOODPECKER_DATABASE_DATASOURCE:")
        ]
        self.assertEqual(len(values), 1)
        db, _, query = values[0].partition("?")
        self.assertEqual(db, "/var/lib/woodpecker/woodpecker.sqlite")
        self.assertEqual(
            parse_qs(query),
            {
                "_journal_mode": ["WAL"],
                "_busy_timeout": ["30000"],
                "_txlock": ["immediate"],
            },
        )
        self.assertIn("- woodpecker-server-data:/var/lib/woodpecker/", lines)

if __name__ == "__main__":
    unittest.main()
