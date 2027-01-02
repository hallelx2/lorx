#!/usr/bin/env python3
"""Config generation, and what a deploy keeps from the running config, for deploy/gcp/server-config.py."""

from __future__ import annotations

import os
import stat
import subprocess
import sys
import tempfile
import tomllib
import unittest
from pathlib import Path

HERE = Path(__file__).resolve().parent
SCRIPT = HERE / "server-config.py"

MAIL_PASSWORD = "mail-password-not-for-logs"
WEBHOOK_SECRET = "webhook-secret-not-for-logs"
PRIVATE_KEY = "-----BEGIN TEST KEY-----\nnot-a-real-key\n-----END TEST KEY-----"
SECRETS_KEY_FILE = "/etc/lorx/secrets.master.key"
PREVIOUS_KEY_FILE = "/etc/lorx/secrets.previous.key"


GITHUB_SIGN_IN = (
    "\n[github]\n"
    'client_id = "laptop-client"\n'
    'client_secret = "laptop-github-secret"\n'
)


def write_laptop(home: Path, extra: str = "", sign_in: str = GITHUB_SIGN_IN) -> Path:
    conf = home / ".config" / "lorx"
    conf.mkdir(parents=True)
    (conf / "mail.env").write_text(
        "\n".join(
            [
                "LORX_MAIL_ADDRESS=hello@example.test",
                f"LORX_MAIL_PASSWORD={MAIL_PASSWORD}",
                "LORX_MAIL_SMTP_HOST=mail.example.test",
                "LORX_MAIL_SMTP_PORT=465",
            ]
        )
        + "\n"
    )
    laptop = conf / "lorx.toml"
    laptop.write_text(
        'listen = "127.0.0.1:4040"\n'
        + extra
        + sign_in
    )
    return laptop


def generate(home: Path, laptop: Path, ssh: bool = False) -> subprocess.CompletedProcess[str]:
    env = os.environ.copy()
    env["HOME"] = str(home)
    cmd = [sys.executable, str(SCRIPT)]
    if ssh:
        cmd.append("--ssh")
    cmd.append(str(laptop))
    return subprocess.run(cmd, check=False, capture_output=True, text=True, env=env)


def merge(
    existing: Path, generated: Path, in_place: bool = False
) -> subprocess.CompletedProcess[str]:
    cmd = [sys.executable, str(SCRIPT)]
    if in_place:
        cmd.append("--in-place")
    cmd += ["--keep-running", str(existing), str(generated)]
    return subprocess.run(cmd, check=False, capture_output=True, text=True)


class GenerateTests(unittest.TestCase):
    def test_generated_config_has_no_github_app(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            home = Path(tmp)
            laptop = write_laptop(
                home,
                extra=(
                    "\n[github_app]\n"
                    'app_id = "999"\n'
                    'private_key_file = "/laptop/github-app.pem"\n'
                    f'webhook_secret = "{WEBHOOK_SECRET}"\n'
                ),
            )
            result = generate(home, laptop)
            self.assertEqual(result.returncode, 0, result.stderr)
            parsed = tomllib.loads(result.stdout)
            self.assertNotIn("github_app", parsed)
            self.assertEqual(parsed["github"]["client_id"], "laptop-client")
            self.assertEqual(parsed["public_url"], "https://git.lorx.space")
            self.assertNotIn("[github_app]", result.stdout)
            self.assertNotIn(WEBHOOK_SECRET, result.stderr)

    def test_ssh_flag_still_writes_ssh_listen(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            home = Path(tmp)
            laptop = write_laptop(home)
            result = generate(home, laptop, ssh=True)
            self.assertEqual(result.returncode, 0, result.stderr)
            parsed = tomllib.loads(result.stdout)
            self.assertEqual(parsed["ssh"]["listen"], "0.0.0.0:22")
            self.assertNotIn("github_app", parsed)


class MergeTests(unittest.TestCase):
    def generated_file(self, directory: Path) -> Path:
        home = directory / "home"
        home.mkdir()
        laptop = write_laptop(home)
        result = generate(home, laptop)
        self.assertEqual(result.returncode, 0, result.stderr)
        generated = directory / "lorx.toml.new"
        generated.write_text(result.stdout)
        return generated

    def test_missing_existing_config_leaves_generated_unchanged(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            directory = Path(tmp)
            generated = self.generated_file(directory)
            before = generated.read_text()
            result = merge(directory / "missing.toml", generated)
            self.assertEqual(result.returncode, 0, result.stderr)
            self.assertEqual(result.stdout, before)
            self.assertNotIn("github_app", tomllib.loads(result.stdout))

    def test_existing_config_without_github_app_leaves_generated_unchanged(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            directory = Path(tmp)
            generated = self.generated_file(directory)
            before = generated.read_text()
            existing = directory / "lorx.toml"
            existing.write_text(before)
            result = merge(existing, generated)
            self.assertEqual(result.returncode, 0, result.stderr)
            self.assertEqual(result.stdout, before)
            self.assertNotIn("[github_app]", result.stdout)

    def test_existing_github_app_is_kept(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            directory = Path(tmp)
            generated = self.generated_file(directory)
            existing = directory / "lorx.toml"
            existing.write_text(
                generated.read_text()
                + "\n[github_app]\n"
                + 'app_id = "123456"\n'
                + 'private_key_file = "/etc/lorx/github-app.pem"\n'
                + f'webhook_secret = "{WEBHOOK_SECRET}"\n'
                + 'api_base = "https://github.example.test/api/v3"\n'
            )
            result = merge(existing, generated)
            self.assertEqual(result.returncode, 0, result.stderr)
            parsed = tomllib.loads(result.stdout)
            self.assertEqual(parsed["github_app"]["app_id"], "123456")
            self.assertEqual(
                parsed["github_app"]["private_key_file"], "/etc/lorx/github-app.pem"
            )
            self.assertEqual(parsed["github_app"]["webhook_secret"], WEBHOOK_SECRET)
            self.assertEqual(
                parsed["github_app"]["api_base"], "https://github.example.test/api/v3"
            )
            self.assertEqual(parsed["public_url"], "https://git.lorx.space")
            self.assertEqual(parsed["mail"]["smtp"]["password"], MAIL_PASSWORD)
            self.assertNotIn(WEBHOOK_SECRET, result.stderr)
            self.assertNotIn(MAIL_PASSWORD, result.stderr)

    def test_inline_private_key_is_kept(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            directory = Path(tmp)
            generated = self.generated_file(directory)
            existing = directory / "lorx.toml"
            existing.write_text(
                generated.read_text()
                + "\n[github_app]\n"
                + 'app_id = "123456"\n'
                + f'private_key = """{PRIVATE_KEY}"""\n'
                + f'webhook_secret = "{WEBHOOK_SECRET}"\n'
            )
            result = merge(existing, generated)
            self.assertEqual(result.returncode, 0, result.stderr)
            parsed = tomllib.loads(result.stdout)
            self.assertEqual(parsed["github_app"]["private_key"], PRIVATE_KEY)
            self.assertNotIn(PRIVATE_KEY, result.stderr)

    def test_in_place_merge_does_not_print_secrets(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            directory = Path(tmp)
            generated = self.generated_file(directory)
            existing = directory / "lorx.toml"
            existing.write_text(
                generated.read_text()
                + "\n[github_app]\n"
                + 'app_id = "123456"\n'
                + 'private_key_file = "/etc/lorx/github-app.pem"\n'
                + f'webhook_secret = "{WEBHOOK_SECRET}"\n'
            )
            result = merge(existing, generated, in_place=True)
            self.assertEqual(result.returncode, 0, result.stderr)
            self.assertEqual(result.stdout, "")
            self.assertEqual(result.stderr, "")
            parsed = tomllib.loads(generated.read_text())
            self.assertEqual(parsed["github_app"]["webhook_secret"], WEBHOOK_SECRET)
            mode = stat.S_IMODE(generated.stat().st_mode)
            self.assertEqual(mode, 0o640)

    def test_incomplete_github_app_fails_without_printing_the_secret(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            directory = Path(tmp)
            generated = self.generated_file(directory)
            before = generated.read_text()
            existing = directory / "lorx.toml"
            existing.write_text(
                generated.read_text()
                + "\n[github_app]\n"
                + 'app_id = "123456"\n'
                + f'webhook_secret = "{WEBHOOK_SECRET}"\n'
            )
            result = merge(existing, generated, in_place=True)
            self.assertNotEqual(result.returncode, 0)
            self.assertIn("private_key", result.stderr)
            self.assertNotIn(WEBHOOK_SECRET, result.stderr)
            self.assertNotIn(WEBHOOK_SECRET, result.stdout)
            self.assertEqual(generated.read_text(), before)

    def test_invalid_existing_toml_fails_without_dumping_the_file(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            directory = Path(tmp)
            generated = self.generated_file(directory)
            existing = directory / "lorx.toml"
            existing.write_text(f'webhook_secret = "{WEBHOOK_SECRET}\n')
            result = merge(existing, generated)
            self.assertNotEqual(result.returncode, 0)
            self.assertIn("not valid TOML", result.stderr)
            self.assertNotIn(WEBHOOK_SECRET, result.stderr)
            self.assertNotIn(WEBHOOK_SECRET, result.stdout)

    def running(self, directory: Path, generated: Path, extra: str) -> Path:
        existing = directory / "lorx.toml"
        existing.write_text(generated.read_text() + extra)
        return existing

    def generated_without_sign_in(self, directory: Path) -> Path:
        home = directory / "home"
        home.mkdir()
        result = generate(home, write_laptop(home, sign_in=""))
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertNotIn("github", tomllib.loads(result.stdout))
        generated = directory / "lorx.toml.new"
        generated.write_text(result.stdout)
        return generated

    def test_sign_in_the_laptop_does_not_have_is_kept(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            directory = Path(tmp)
            generated = self.generated_without_sign_in(directory)
            existing = self.running(
                directory,
                generated,
                '\n[github]\nclient_id = "vm-github"\nclient_secret = "vm-github-secret"\n'
                '\n[google]\nclient_id = "vm-google"\nclient_secret = "vm-google-secret"\n',
            )
            result = merge(existing, generated, in_place=True)
            self.assertEqual(result.returncode, 0, result.stderr)
            self.assertEqual(result.stdout + result.stderr, "")
            parsed = tomllib.loads(generated.read_text())
            self.assertEqual(
                parsed["github"], {"client_id": "vm-github", "client_secret": "vm-github-secret"}
            )
            self.assertEqual(
                parsed["google"], {"client_id": "vm-google", "client_secret": "vm-google-secret"}
            )

    def test_sign_in_from_the_laptop_wins_over_the_running_one(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            directory = Path(tmp)
            generated = self.generated_file(directory)
            existing = directory / "lorx.toml"
            existing.write_text(generated.read_text().replace("laptop-client", "old-client"))
            result = merge(existing, generated)
            self.assertEqual(result.returncode, 0, result.stderr)
            self.assertEqual(tomllib.loads(result.stdout)["github"]["client_id"], "laptop-client")

    def test_existing_secrets_are_kept(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            directory = Path(tmp)
            generated = self.generated_file(directory)
            existing = self.running(
                directory,
                generated,
                "\n[secrets]\n"
                + f'master_key_file = "{SECRETS_KEY_FILE}"\n'
                + f'previous_key_files = ["{PREVIOUS_KEY_FILE}"]\n',
            )
            result = merge(existing, generated)
            self.assertEqual(result.returncode, 0, result.stderr)
            parsed = tomllib.loads(result.stdout)
            self.assertEqual(parsed["secrets"]["master_key_file"], SECRETS_KEY_FILE)
            self.assertEqual(parsed["secrets"]["previous_key_files"], [PREVIOUS_KEY_FILE])
            self.assertNotIn(SECRETS_KEY_FILE, result.stderr)
            self.assertNotIn(PREVIOUS_KEY_FILE, result.stderr)

    def test_in_place_merge_keeps_secrets_without_printing_them(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            directory = Path(tmp)
            generated = self.generated_file(directory)
            existing = self.running(
                directory,
                generated,
                "\n[secrets]\n"
                + f'master_key_file = "{SECRETS_KEY_FILE}"\n'
                + f'previous_key_files = ["{PREVIOUS_KEY_FILE}"]\n',
            )
            result = merge(existing, generated, in_place=True)
            self.assertEqual(result.returncode, 0, result.stderr)
            self.assertEqual(result.stdout, "")
            self.assertEqual(result.stderr, "")
            parsed = tomllib.loads(generated.read_text())
            self.assertEqual(parsed["secrets"]["master_key_file"], SECRETS_KEY_FILE)
            self.assertEqual(parsed["secrets"]["previous_key_files"], [PREVIOUS_KEY_FILE])
            self.assertNotIn(SECRETS_KEY_FILE, result.stdout + result.stderr)
            self.assertNotIn(PREVIOUS_KEY_FILE, result.stdout + result.stderr)

    def test_secrets_that_are_not_a_table_fail_without_printing_them(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            directory = Path(tmp)
            generated = self.generated_file(directory)
            before = generated.read_text()
            existing = directory / "lorx.toml"
            existing.write_text(f'secrets = "{SECRETS_KEY_FILE}"\n' + generated.read_text())
            result = merge(existing, generated, in_place=True)
            self.assertNotEqual(result.returncode, 0)
            self.assertIn("[secrets] is not a table", result.stderr)
            self.assertNotIn(SECRETS_KEY_FILE, result.stdout + result.stderr)
            self.assertEqual(generated.read_text(), before)

    def test_a_section_the_deploy_would_drop_stops_it(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            directory = Path(tmp)
            generated = self.generated_file(directory)
            before = generated.read_text()
            existing = self.running(
                directory, generated, f'\n[metrics]\nkey = "{WEBHOOK_SECRET}"\n'
            )
            result = merge(existing, generated, in_place=True)
            self.assertNotEqual(result.returncode, 0)
            self.assertIn("metrics", result.stderr)
            self.assertNotIn(WEBHOOK_SECRET, result.stdout + result.stderr)
            self.assertEqual(generated.read_text(), before)

    def test_a_nested_setting_the_deploy_would_drop_stops_it(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            directory = Path(tmp)
            generated = self.generated_file(directory)
            existing = directory / "lorx.toml"
            existing.write_text(
                generated.read_text().replace("proxy_hops = 1", "proxy_hops = 1\nhand_added = true")
            )
            result = merge(existing, generated)
            self.assertNotEqual(result.returncode, 0)
            self.assertIn("auth.hand_added", result.stderr)

    def test_dropping_git_over_ssh_stops_it(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            directory = Path(tmp)
            generated = self.generated_file(directory)
            existing = directory / "lorx.toml"
            existing.write_text(
                generate(
                    directory / "home", directory / "home/.config/lorx/lorx.toml", ssh=True
                ).stdout
            )
            result = merge(existing, generated)
            self.assertNotEqual(result.returncode, 0)
            self.assertIn("ssh", result.stderr)

    def test_a_runner_pool_the_deploy_would_drop_stops_it(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            directory = Path(tmp)
            generated = self.generated_file(directory)
            existing = self.running(
                directory, generated, '\n[[runner_pools]]\nname = "added-by-hand"\nowner = "someone"\n'
            )
            result = merge(existing, generated)
            self.assertNotEqual(result.returncode, 0)
            self.assertIn("runner_pools.added-by-hand", result.stderr)

    def test_control_characters_are_kept(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            directory = Path(tmp)
            generated = self.generated_file(directory)
            existing = self.running(
                directory,
                generated,
                '\n[github_app]\napp_id = "1"\nprivate_key_file = "/k"\n'
                'webhook_secret = "a\\bb\\fc\\u001Fd\\u007Fe\\n"\n',
            )
            result = merge(existing, generated)
            self.assertEqual(result.returncode, 0, result.stderr)
            self.assertEqual(
                tomllib.loads(result.stdout)["github_app"]["webhook_secret"], "a\bb\fc\x1fd\x7fe\n"
            )


if __name__ == "__main__":
    unittest.main()
