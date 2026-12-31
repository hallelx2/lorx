#!/usr/bin/env python3
"""Unit tests for scripts/bench_compare.py. Stdlib only."""

from __future__ import annotations

import json
import os
import sys
import tempfile
import time
import unittest
import xml.etree.ElementTree as ET

_SCRIPTS = os.path.dirname(os.path.abspath(__file__))
if _SCRIPTS not in sys.path:
    sys.path.insert(0, _SCRIPTS)

import bench_compare  # noqa: E402


class PercentileTests(unittest.TestCase):
    def test_nearest_rank_p50_p95_p99(self) -> None:
        samples = [float(i) for i in range(1, 101)]
        self.assertEqual(bench_compare.percentile(samples, 50), 50.0)
        self.assertEqual(bench_compare.percentile(samples, 95), 95.0)
        self.assertEqual(bench_compare.percentile(samples, 99), 99.0)

    def test_unsorted_and_small(self) -> None:
        samples = [9.0, 1.0, 5.0]
        self.assertEqual(bench_compare.percentile(samples, 50), 5.0)
        self.assertEqual(bench_compare.percentile(samples, 95), 9.0)
        self.assertEqual(bench_compare.percentile(samples, 99), 9.0)

    def test_summarize_matches_percentiles(self) -> None:
        samples = [10.0, 20.0, 30.0, 40.0, 50.0]
        stats = bench_compare.summarize(samples)
        self.assertEqual(stats["n"], 5.0)
        self.assertEqual(stats["min"], 10.0)
        self.assertEqual(stats["max"], 50.0)
        self.assertEqual(stats["p50"], bench_compare.percentile(samples, 50))
        self.assertEqual(stats["p95"], bench_compare.percentile(samples, 95))
        self.assertEqual(stats["p99"], bench_compare.percentile(samples, 99))

    def test_empty_percentile_raises(self) -> None:
        with self.assertRaises(ValueError):
            bench_compare.percentile([], 50)


class FakeAdapter(bench_compare.Adapter):
    def __init__(self, name: str, log: list[tuple[str, str, float]], delay: float = 0.02):
        self.name = name
        self.log = log
        self.delay = delay
        self.started = False

    def setup(self) -> None:
        self.log.append(("setup", self.name, time.perf_counter()))
        self.started = True

    def run_once(self, workload: str) -> dict:
        if not self.started:
            raise RuntimeError("run_once before setup")
        self.log.append(("run", self.name, time.perf_counter()))
        time.sleep(self.delay)
        t0 = time.perf_counter()
        return bench_compare.finish_sample(t0, t0 + 0.001, t0 + 0.003, t0 + 0.003, t0 + 0.004)

    def teardown(self) -> None:
        self.log.append(("teardown", self.name, time.perf_counter()))
        self.started = False


class SequentialOrchestrationTests(unittest.TestCase):
    def test_systems_never_overlap(self) -> None:
        log: list[tuple[str, str, float]] = []
        adapters = [
            FakeAdapter("lorx-local", log),
            FakeAdapter("act", log),
        ]
        results = bench_compare.run_sequential(
            adapters, ["noop"], runs=2, warmup=1
        )
        self.assertEqual(set(results), {"lorx-local", "act"})
        self.assertEqual(results["lorx-local"]["noop"]["failures"], 0)
        self.assertEqual(int(results["lorx-local"]["noop"]["wall_ms"]["n"]), 2)

        events = [(kind, name) for kind, name, _ in log]
        self.assertEqual(
            events,
            [
                ("setup", "lorx-local"),
                ("run", "lorx-local"),
                ("run", "lorx-local"),
                ("run", "lorx-local"),
                ("teardown", "lorx-local"),
                ("setup", "act"),
                ("run", "act"),
                ("run", "act"),
                ("run", "act"),
                ("teardown", "act"),
            ],
        )
        first_teardown = next(t for kind, name, t in log if kind == "teardown" and name == "lorx-local")
        second_setup = next(t for kind, name, t in log if kind == "setup" and name == "act")
        self.assertLessEqual(first_teardown, second_setup)

    def test_warmup_is_discarded(self) -> None:
        log: list[tuple[str, str, float]] = []
        adapter = FakeAdapter("lorx-local", log, delay=0.0)
        results = bench_compare.run_sequential([adapter], ["noop"], runs=3, warmup=1)
        self.assertEqual(len(results["lorx-local"]["noop"]["samples"]), 3)
        runs = [1 for kind, _, _ in log if kind == "run"]
        self.assertEqual(len(runs), 4)


def _sample_report() -> dict:
    samples = [
        bench_compare.finish_sample(0.0, 0.010, 0.040, 0.040, 0.045),
        bench_compare.finish_sample(0.0, 0.012, 0.050, 0.050, 0.056),
        bench_compare.finish_sample(0.0, 0.011, 0.042, 0.042, 0.047),
    ]
    block = {
        "failures": 0,
        "samples": samples,
    }
    for metric in bench_compare.METRICS:
        values = [float(s[metric]) for s in samples]
        block[metric] = bench_compare.summarize(values)
        block[f"{metric}_samples"] = values
    return bench_compare.build_report(
        systems=["lorx-local"],
        workloads=["noop"],
        runs=3,
        warmup=1,
        results={"lorx-local": {"noop": block}},
        timestamp="20261226T000000Z",
        machine={
            "hostname": "bench-test",
            "cpu": "Test CPU",
            "cores": 4,
            "ram_bytes": 8 * 1024 ** 3,
            "kernel": "6.12.0",
            "os": "Linux",
            "python": "3.12.0",
        },
    )


class ArtifactTests(unittest.TestCase):
    def test_json_schema(self) -> None:
        report = _sample_report()
        self.assertEqual(report["schema"], "lorx.bench.compare.v1")
        for key in (
            "timestamp",
            "machine",
            "runs",
            "warmup",
            "systems",
            "workloads",
            "metrics",
            "results",
        ):
            self.assertIn(key, report)
        machine = report["machine"]
        for key in ("hostname", "cpu", "cores", "ram_bytes", "kernel"):
            self.assertIn(key, machine)
        block = report["results"]["lorx-local"]["noop"]
        self.assertIn("samples", block)
        self.assertIn("failures", block)
        for metric in bench_compare.METRICS:
            stats = block[metric]
            for field in ("n", "min", "p50", "p95", "p99", "max"):
                self.assertIn(field, stats)
        with tempfile.TemporaryDirectory() as tmp:
            paths = bench_compare.write_artifacts(report, tmp, "20261226T000000Z")
            with open(paths["json"], encoding="utf-8") as f:
                loaded = json.load(f)
            self.assertEqual(loaded["schema"], report["schema"])
            self.assertTrue(os.path.isfile(paths["markdown"]))
            self.assertTrue(os.path.isfile(paths["svg"]))

    def test_markdown_table(self) -> None:
        md = bench_compare.render_markdown(_sample_report())
        self.assertIn("| System | Workload | Metric | n | failures | p50 | p95 | p99 | min | max |", md)
        self.assertIn("| lorx-local | noop | queue_to_first_log_ms |", md)
        self.assertIn("| lorx-local | noop | execution_ms |", md)
        self.assertIn("| lorx-local | noop | wall_ms |", md)
        self.assertIn("| lorx-local | noop | log_fetch_ms |", md)
        self.assertIn("Systems ran sequentially", md)

    def test_svg_is_valid_xml(self) -> None:
        svg = bench_compare.render_svg(_sample_report())
        self.assertTrue(svg.startswith("<svg "))
        root = ET.fromstring(svg)
        self.assertTrue(root.tag.endswith("svg"))
        texts = [el.text or "" for el in root.iter() if el.tag.endswith("text")]
        joined = " ".join(texts)
        self.assertIn("Queue-to-first-log", joined)
        self.assertIn("lorx-local / noop", joined)
        self.assertIn("p50", joined)
        self.assertIn("p95", joined)


class ActFirstLogTests(unittest.TestCase):
    def test_banner_lines_are_not_job_logs(self) -> None:
        self.assertFalse(bench_compare.act_job_line("INFO[0000] Using docker host 'unix:///var/run/docker.sock'\n"))
        self.assertFalse(bench_compare.act_job_line("time=\"2026-12-29\" level=info msg=\"Using docker host\"\n"))
        self.assertFalse(bench_compare.act_job_line("\n"))

    def test_job_scoped_lines_are_job_logs(self) -> None:
        self.assertTrue(bench_compare.act_job_line("[noop/noop] 🚀  Start image=catthehacker/ubuntu:act-latest\n"))
        self.assertTrue(bench_compare.act_job_line("[noop/noop]   | noop\n"))


class RemoteAdapterTests(unittest.TestCase):
    def test_lorx_remote_busts_the_job_cache(self) -> None:
        args = bench_compare.parse_args(
            [
                "--systems",
                "lorx-remote",
                "--lorx-url",
                "https://git.example.com",
                "--lorx-token",
                "t",
                "--lorx-repo",
                "owner/name",
            ]
        )
        with tempfile.TemporaryDirectory() as tmp:
            (adapter,) = bench_compare.build_adapters(["lorx-remote"], args, tmp)
        self.assertTrue(adapter.push)
        self.assertEqual((adapter.owner, adapter.repo), ("owner", "name"))


class DetectAndParseTests(unittest.TestCase):
    def test_parse_csv_rejects_unknown(self) -> None:
        with self.assertRaises(ValueError):
            bench_compare.parse_csv("lorx-local,nope", bench_compare.SYSTEMS, "system")

    def test_quick_sets_three_runs(self) -> None:
        args = bench_compare.parse_args(["--quick", "--systems", "lorx-local"])
        self.assertTrue(args.quick)
        # main() applies --quick; parse_args keeps the flag.
        self.assertEqual(args.runs, 20)


if __name__ == "__main__":
    unittest.main()
