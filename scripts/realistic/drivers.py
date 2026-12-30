[... earlier output omitted: 571 lines, 21032 characters dropped from the start ...]
    def setup(self) -> None:
        http_json("GET", f"{self.api}/repos/{self.repo}", headers=self._headers())

    def run_workflow(
        self, repo_dir: str, shape: str, sha: str, timeout: float
    ) -> dict[str, Any]:
        remote = f"https://x-access-token:{self.token}@github.com/{self.repo}.git"
        remotes = run(["git", "remote"], cwd=repo_dir)
        if "github" not in (remotes.stdout or "").split():
            bench_e2e.git(repo_dir, ["remote", "add", "github", remote])
        t0 = time.perf_counter()
        bench_e2e.git(repo_dir, ["push", "-q", "-f", "github", "HEAD:main"])
        http_json(
            "POST",
            f"{self.api}/repos/{self.repo}/actions/workflows/{shape}.yml/dispatches",
            {"ref": "main"},
            headers=self._headers(),
        )
        run_id = None
        deadline = time.time() + 60
        while time.time() < deadline and run_id is None:
            body = http_json(
                "GET",
                f"{self.api}/repos/{self.repo}/actions/workflows/{shape}.yml/runs?event=workflow_dispatch&per_page=5",
                headers=self._headers(),
            )
            for item in (body or {}).get("workflow_runs") or []:
                run_id = item["id"]
                break
            time.sleep(0.5)
        if run_id is None:
            raise RuntimeError("GitHub did not create a run")
        detail: dict[str, Any] = {}
        deadline = time.time() + timeout
        while time.time() < deadline:
            detail = http_json(
                "GET",
                f"{self.api}/repos/{self.repo}/actions/runs/{run_id}",
                headers=self._headers(),
            ) or {}
            if detail.get("status") == "completed":
                break
            time.sleep(0.5)
        wall_ms = (time.perf_counter() - t0) * 1000.0
        jobs_body = http_json(
            "GET",
            f"{self.api}/repos/{self.repo}/actions/runs/{run_id}/jobs",
            headers=self._headers(),
        ) or {}
        jobs = {}
        job_times = {}
        logs_chunks = []
        for job in jobs_body.get("jobs") or []:
            jobs[job.get("name")] = job.get("conclusion") or job.get("status")
            job_times[job.get("name")] = {
                "started": job.get("started_at"),
                "finished": job.get("completed_at"),
            }
            try:
                log = http_json(
                    "GET",
                    f"{self.api}/repos/{self.repo}/actions/jobs/{job['id']}/logs",
                    headers=self._headers(),
                )
                if isinstance(log, str):
                    logs_chunks.append(log)
            except RuntimeError:
                pass
        return {
            "ok": detail.get("conclusion") == "success",
            "status": detail.get("conclusion"),
            "wall_ms": wall_ms,
            "logs": "\n".join(logs_chunks),
            "jobs": jobs,
            "job_times": job_times,
            "run": run_id,
            "sha": sha,
        }


class ComposeDriver(Driver):
    """Shared docker-compose lifecycle for Forgejo, GitLab and Woodpecker."""

    def __init__(self, name: str, work: str, compose_file: str) -> None:
        self.name = name
        self.work = work
        self.compose_file = compose_file

    def _compose(self, args: list[str], timeout: float = 120) -> subprocess.CompletedProcess[str]:
        cmd = ["docker", "compose", "-p", f"lorx-bench-{self.name}", "-f", self.compose_file, *args]
        return subprocess.run(cmd, text=True, capture_output=True, timeout=timeout)


class ForgejoDriver(ComposeDriver):
    def __init__(self, work: str, realistic_dir: str) -> None:
        super().__init__(
            "forgejo",
            work,
            os.path.join(realistic_dir, "compose", "forgejo.yml"),
        )
        self.url = "http://127.0.0.1:3300"
        self.user = "bench"
        self.password = "bench-forgejo-pass"
        self.token = ""
        self.repo = "realistic"
        self.children = bench_compare.ChildProcs()
        self.ready = False

    def _auth(self) -> dict[str, str]:
        return {"Authorization": f"token {self.token}"}

    def setup(self) -> None:
        if self.ready:
            return
        if not which("docker"):
            raise RuntimeError("docker is required for forgejo")
        os.makedirs(self.work, exist_ok=True)
        up = self._compose(["up", "-d"], timeout=180)
        if up.returncode != 0:
            raise RuntimeError(up.stderr or up.stdout)
        deadline = time.time() + 180
        while time.time() < deadline:
            try:
                urllib.request.urlopen(self.url + "/api/v1/version", timeout=2)
                break
            except Exception:
                time.sleep(1)
        else:
            raise RuntimeError("forgejo did not become healthy")
        subprocess.run(
            [
                "docker",
                "compose",
                "-p",
                "lorx-bench-forgejo",
                "-f",
                self.compose_file,
                "exec",
                "-T",
                "-u",
                "git",
                "forgejo",
                "forgejo",
                "admin",
                "user",
                "create",
                "--admin",
                "--username",
                self.user,
                "--password",
                self.password,
                "--email",
                "bench@lorx.test",
                "--must-change-password=false",
            ],
            check=False,
            capture_output=True,
            text=True,
        )
        token_body = http_json(
            "POST",
            f"{self.url}/api/v1/users/{self.user}/tokens",
            {"name": f"bench-{os.getpid()}", "scopes": ["all"]},
            headers={
                "Authorization": "Basic "
                + __import__("base64").b64encode(
                    f"{self.user}:{self.password}".encode()
                ).decode()
            },
        )
        self.token = (token_body or {}).get("sha1") or (token_body or {}).get("token") or ""
        if not self.token:
            raise RuntimeError(f"forgejo token create failed: {token_body}")
        try:
            http_json(
                "POST",
                f"{self.url}/api/v1/user/repos",
                {"name": self.repo, "private": False, "auto_init": False},
                headers=self._auth(),
            )
        except RuntimeError:
            pass
        runner_token = self._runner_token()
        runner_bin = ensure_binary(
            "forgejo-runner",
            os.path.join(self.work, "bin"),
            lambda dest: download(
                "https://code.forgejo.org/forgejo/runner/releases/download/"
                "v13.3.0/forgejo-runner-13.3.0-linux-amd64",
                dest,
            ),
        )
        runner_dir = os.path.join(self.work, "runner")
        os.makedirs(runner_dir, exist_ok=True)
        registered = subprocess.run(
            [
                runner_bin,
                "register",
                "--no-interactive",
                "--instance",
                self.url,
                "--token",
                runner_token,
                "--name",
                "bench-runner",
                "--labels",
                "ubuntu-latest:host",
            ],
            cwd=runner_dir,
            capture_output=True,
            text=True,
        )
        if registered.returncode != 0:
            raise RuntimeError(
                "forgejo-runner register failed: "
                + (registered.stderr or registered.stdout or "")
            )
        self.cache_dir = os.path.join(self.work, "forgejo-cache")
        os.makedirs(self.cache_dir, exist_ok=True)
        config_path = os.path.join(runner_dir, "config.yaml")
        generated = subprocess.run(
            [runner_bin, "generate-config"],
            capture_output=True,
            text=True,
        )
        config_text = generated.stdout or ""
        config_text = config_text.replace("enabled: false", "enabled: true")
        if "dir:" in config_text:
            # Point the internal cache server at a directory the harness can wipe.
            lines = []
            in_cache = False
            replaced_dir = False
            for line in config_text.splitlines():
                if line.startswith("cache:"):
                    in_cache = True
                elif line and not line.startswith(" ") and not line.startswith("#"):
                    in_cache = False
                if in_cache and line.strip().startswith("dir:"):
                    lines.append(f'  dir: "{self.cache_dir}"')
                    replaced_dir = True
                    continue
                if in_cache and line.strip().startswith("enabled:"):
                    lines.append("  enabled: true")
                    continue
                if in_cache and line.strip().startswith("host:"):
                    lines.append('  host: "127.0.0.1"')
                    continue
                lines.append(line)
            config_text = "\n".join(lines) + "\n"
            if not replaced_dir:
                config_text += f'\ncache:\n  enabled: true\n  dir: "{self.cache_dir}"\n  host: "127.0.0.1"\n'
        else:
            config_text += (
                f'\ncache:\n  enabled: true\n  dir: "{self.cache_dir}"\n'
                '  host: "127.0.0.1"\n'
            )
        with open(config_path, "w", encoding="utf-8") as f:
            f.write(config_text)
        log_f = open(os.path.join(self.work, "runner.log"), "w", encoding="utf-8")
        self.children.start(
            [runner_bin, "daemon", "-c", config_path],
            cwd=runner_dir,
            stdout=log_f,
            stderr=subprocess.STDOUT,
        )
        self.ready = True

    def wipe_caches(self) -> None:
        cache_dir = getattr(self, "cache_dir", None)
        if not cache_dir:
            return
        os.makedirs(cache_dir, exist_ok=True)
        for name in os.listdir(cache_dir):
            path = os.path.join(cache_dir, name)
            if os.path.isdir(path) and not os.path.islink(path):
                shutil.rmtree(path, ignore_errors=True)
            else:
                try:
                    os.remove(path)
                except OSError:
                    pass

    def _runner_token(self) -> str:
        gen = subprocess.run(
            [
                "docker",
                "compose",
                "-p",
                "lorx-bench-forgejo",
                "-f",
                self.compose_file,
                "exec",
                "-T",
                "-u",
                "git",
                "forgejo",
                "forgejo",
                "forgejo-cli",
                "actions",
                "generate-runner-token",
            ],
            capture_output=True,
            text=True,
        )
        token = ""
        for line in (gen.stdout or "").splitlines():
            line = line.strip()
            if line and " " not in line and len(line) >= 16:
                token = line
        if token:
            return token
        for path in (
            "/api/v1/admin/runners/registration-token",
            "/api/v1/admin/actions/runners/registration-token",
        ):
            try:
                body = http_json("GET", self.url + path, headers=self._auth())
            except RuntimeError:
                try:
                    body = http_json("POST", self.url + path, {}, headers=self._auth())
                except RuntimeError:
                    continue
            if isinstance(body, dict):
                token = str(body.get("token") or "")
            elif isinstance(body, str):
                token = body.strip()
            if token:
                return token
        raise RuntimeError(
            "could not obtain a Forgejo runner registration token: "
            + (gen.stderr or gen.stdout or "")
        )

    def run_workflow(
        self, repo_dir: str, shape: str, sha: str, timeout: float
    ) -> dict[str, Any]:
        remote = (
            f"http://{self.user}:{self.password}@127.0.0.1:3300/"
            f"{self.user}/{self.repo}.git"
        )
        remotes = run(["git", "remote"], cwd=repo_dir)
        if "forgejo" not in (remotes.stdout or "").split():
            bench_e2e.git(repo_dir, ["remote", "add", "forgejo", remote])
        t0 = time.perf_counter()
        bench_e2e.git(repo_dir, ["push", "-q", "-f", "forgejo", "HEAD:main"])
        wait_forgejo_sha(self.url, self.user, self.repo, sha, self.token)
        deadline = time.time() + timeout
        detail: dict[str, Any] = {}
        while time.time() < deadline:
            try:
                body = http_json(
                    "GET",
                    f"{self.url}/api/v1/repos/{self.user}/{self.repo}/actions/runs"
                    f"?head_sha={sha}&limit=10",
                    headers=self._auth(),
                )
            except RuntimeError:
                body = None
            runs = []
            if isinstance(body, dict):
                runs = body.get("workflow_runs") or body.get("runs") or []
            elif isinstance(body, list):
                runs = body
            if runs:
                detail = runs[0]
                status = str(
                    detail.get("status") or detail.get("conclusion") or ""
                ).lower()
                if status in (
                    "success",
                    "failure",
                    "completed",
                    "cancelled",
                    "skipped",
                ):
                    break
            time.sleep(0.5)
        wall_ms = (time.perf_counter() - t0) * 1000.0
        run_id = detail.get("id")
        jobs: dict[str, str] = {}
        job_times: dict[str, Any] = {}
        logs: list[str] = []
        if run_id is not None:
            try:
                listed = http_json(
                    "GET",
                    f"{self.url}/api/v1/repos/{self.user}/{self.repo}/actions/runs/{run_id}/jobs",
                    headers=self._auth(),
                )
            except RuntimeError:
                listed = None
            job_items = []
            if isinstance(listed, dict):
                job_items = listed.get("jobs") or listed.get("workflow_jobs") or []
            elif isinstance(listed, list):
                job_items = listed
            for job in job_items:
                name = str(job.get("name") or job.get("id"))
                jobs[name] = str(job.get("conclusion") or job.get("status") or "")
                job_times[name] = {
                    "started": job.get("started_at") or job.get("started"),
                    "finished": job.get("completed_at") or job.get("stopped"),
                }
                job_id = job.get("id")
                if job_id is None:
                    continue
                try:
                    logs.append(
                        http_text(
                            "GET",
                            f"{self.url}/api/v1/repos/{self.user}/{self.repo}/actions/jobs/{job_id}/logs",
                            headers=self._auth(),
                        )
                    )
                except RuntimeError:
                    pass
        status = str(detail.get("status") or detail.get("conclusion") or "")
        ok = status.lower() in ("success", "completed")
        return {
            "ok": ok,
            "status": status,
            "wall_ms": wall_ms,
            "logs": "\n".join(logs),
            "jobs": jobs,
            "job_times": job_times,
            "run": run_id,
            "sha": sha,
        }

    def teardown(self) -> None:
        self.children.stop()
        self._compose(["down", "-v"], timeout=120)
        self.ready = False


class GitLabDriver(ComposeDriver):
    def __init__(self, work: str, realistic_dir: str) -> None:
        super().__init__(
            "gitlab",
            work,
            os.path.join(realistic_dir, "compose", "gitlab.yml"),
        )
        self.url = "http://127.0.0.1:8929"
        self.token = "lorxbenchgitlabtoken0001"
        self.project_id: int | None = None
        self.children = bench_compare.ChildProcs()

    def _headers(self) -> dict[str, str]:
        return {"PRIVATE-TOKEN": self.token}

    def setup(self) -> None:
        if not which("docker"):
            raise RuntimeError("docker is required for gitlab")
        os.makedirs(self.work, exist_ok=True)
        up = self._compose(["up", "-d"], timeout=300)
        if up.returncode != 0:
            raise RuntimeError(up.stderr or up.stdout)
        deadline = time.time() + 900
        while time.time() < deadline:
            try:
                urllib.request.urlopen(self.url + "/users/sign_in", timeout=3)
                break
            except Exception:
                time.sleep(3)
        else:
            raise RuntimeError("gitlab did not become healthy")
        rails = None
        rails_deadline = time.time() + 300
        while time.time() < rails_deadline:
            rails = subprocess.run(
                [
                "docker",
                "compose",
                "-p",
                "lorx-bench-gitlab",
                "-f",
                self.compose_file,
                "exec",
                "-T",
                "gitlab",
                "gitlab-rails",
                    "runner",
                    "token = User.find_by_username('root').personal_access_tokens.create("
                    "scopes: [:api, :read_repository, :write_repository], name: 'bench', "
                    "expires_at: 7.days.from_now); "
                    "token.set_token('lorxbenchgitlabtoken0001'); token.save!; puts token.token",
                ],
                capture_output=True,
                text=True,
                timeout=180,
            )
            if rails.returncode == 0 and "lorxbenchgitlabtoken0001" in (rails.stdout or ""):
                break
            time.sleep(5)
        else:
            err = ""
            if rails is not None:
                err = (rails.stderr or rails.stdout or "")[:400]
            raise RuntimeError("gitlab token create failed: " + err)
        try:
            proj = http_json(
                "POST",
                f"{self.url}/api/v4/projects",
                {
                    "name": "realistic",
                    "visibility": "private",
                    "initialize_with_readme": False,
                },
                headers=self._headers(),
            )
            self.project_id = int(proj["id"])
        except RuntimeError:
            listed = http_json(
                "GET",
                f"{self.url}/api/v4/projects?search=realistic",
                headers=self._headers(),
            )
            if listed:
                self.project_id = int(listed[0]["id"])
        if self.project_id is None:
            raise RuntimeError("could not create GitLab project")
        self.allow_force_push_main()
        runner = http_json(
            "POST",
            f"{self.url}/api/v4/user/runners",
            {
                "runner_type": "instance_type",
                "description": "bench",
                "run_untagged": True,
            },
            headers=self._headers(),
        )
        auth = (runner or {}).get("token")
        if not auth:
            raise RuntimeError(f"GitLab runner create failed: {runner}")
        runner_bin = ensure_binary(
            "gitlab-runner",
            os.path.join(self.work, "bin"),
            lambda dest: download(
                "https://gitlab-runner-downloads.s3.amazonaws.com/latest/binaries/"
                "gitlab-runner-linux-amd64",
                dest,
            ),
        )
        config = os.path.join(self.work, "gitlab-runner.toml")
        self.builds_dir = os.path.join(self.work, "gitlab-builds")
        self.cache_dir = os.path.join(self.work, "gitlab-cache")
        os.makedirs(self.builds_dir, exist_ok=True)
        os.makedirs(self.cache_dir, exist_ok=True)
        registered = subprocess.run(
            [
                runner_bin,
                "register",
                "--non-interactive",
                "--config",
                config,
                "--url",
                self.url,
                "--token",
                auth,
                "--executor",
                "shell",
                "--builds-dir",
                self.builds_dir,
                "--cache-dir",
                self.cache_dir,
            ],
            cwd=self.work,
            capture_output=True,
            text=True,
        )
        if registered.returncode != 0:
            raise RuntimeError(
                "gitlab-runner register failed: "
                + (registered.stderr or registered.stdout or "")
            )
        if os.path.isfile(config):
            text = open(config, encoding="utf-8").read()
            if 'executor = "shell"' not in text and "executor = 'shell'" not in text:
                with open(config, "a", encoding="utf-8") as f:
                    f.write('\n  executor = "shell"\n')
        log_f = open(os.path.join(self.work, "runner.log"), "w", encoding="utf-8")
        self.children.start(
            [runner_bin, "run", "--config", config, "--working-directory", self.work],
            cwd=self.work,
            stdout=log_f,
            stderr=subprocess.STDOUT,
        )

    def allow_force_push_main(self) -> None:
        """Let the benchmark replace `main` on its disposable GitLab project.

        GitLab protects the default branch of new projects, which rejects the
        force-push that resets `main` for every cell. Turn off default branch
        protection for the instance and unprotect every protected branch on
        the benchmark project.
        """
        try:
            http_json(
                "PUT",
                f"{self.url}/api/v4/application/settings?default_branch_protection=0",
                headers=self._headers(),
            )
        except RuntimeError as exc:
            print(f"gitlab: could not change default branch protection: {exc}", file=sys.stderr)
        if self.project_id is None:
            return
        try:
            protected = http_json(
                "GET",
                f"{self.url}/api/v4/projects/{self.project_id}/protected_branches",
                headers=self._headers(),
            ) or []
        except RuntimeError:
            protected = []
        for branch in protected:
            name = branch.get("name") if isinstance(branch, dict) else None
            if not name:
                continue
            try:
                http_json(
                    "DELETE",
                    f"{self.url}/api/v4/projects/{self.project_id}/protected_branches/"
                    + urllib.parse.quote(str(name), safe=""),
                    headers=self._headers(),
                )
            except RuntimeError as exc:
                print(f"gitlab: could not unprotect {name}: {exc}", file=sys.stderr)

    def wipe_caches(self) -> None:
        cache_dir = getattr(self, "cache_dir", None)
        if cache_dir and os.path.isdir(cache_dir):
            shutil.rmtree(cache_dir, ignore_errors=True)
            os.makedirs(cache_dir, exist_ok=True)
        builds_dir = getattr(self, "builds_dir", None)
        if builds_dir and os.path.isdir(builds_dir):
            shutil.rmtree(builds_dir, ignore_errors=True)
            os.makedirs(builds_dir, exist_ok=True)

    def run_workflow(
        self, repo_dir: str, shape: str, sha: str, timeout: float
    ) -> dict[str, Any]:
        remote = (
            f"http://root:{self.token}@127.0.0.1:8929/root/realistic.git"
        )
        remotes = run(["git", "remote"], cwd=repo_dir)
        if "gitlab" not in (remotes.stdout or "").split():
            bench_e2e.git(repo_dir, ["remote", "add", "gitlab", remote])
        self.allow_force_push_main()
        t0 = time.perf_counter()
        bench_e2e.git(repo_dir, ["push", "-q", "-f", "gitlab", "HEAD:main"])
        deadline = time.time() + timeout
        pipe = None
        while time.time() < deadline:
            pipes = http_json(
                "GET",
                f"{self.url}/api/v4/projects/{self.project_id}/pipelines?sha={sha}",
                headers=self._headers(),
            ) or []
            if pipes:
                pipe = pipes[0]
                if pipe.get("status") in ("success", "failed", "canceled"):
                    break
            time.sleep(1)
        wall_ms = (time.perf_counter() - t0) * 1000.0
        jobs = {}
        job_times = {}
        logs = []
        if pipe:
            listed = http_json(
                "GET",
                f"{self.url}/api/v4/projects/{self.project_id}/pipelines/{pipe['id']}/jobs",
                headers=self._headers(),
            ) or []
            for job in listed:
                jobs[job.get("name")] = job.get("status")
                job_times[job.get("name")] = {
                    "started": job.get("started_at"),
                    "finished": job.get("finished_at"),
                }
                try:
                    trace = http_text(
                        "GET",
                        f"{self.url}/api/v4/projects/{self.project_id}/jobs/{job['id']}/trace",
                        headers=self._headers(),
                    )
                    logs.append(trace)
                except RuntimeError:
                    pass
        return {
            "ok": (pipe or {}).get("status") == "success",
            "status": (pipe or {}).get("status"),
            "wall_ms": wall_ms,
            "logs": "\n".join(logs),
            "jobs": jobs,
            "job_times": job_times,
            "run": (pipe or {}).get("id"),
            "sha": sha,
        }

    def teardown(self) -> None:
        self.children.stop()
        self._compose(["down", "-v"], timeout=180)


def _woodpecker_log_text(payload: Any) -> str:
    if payload is None:
        return ""
    if isinstance(payload, str):
        return payload
    lines: list[str] = []
    items = payload if isinstance(payload, list) else [payload]
    for item in items:
        if isinstance(item, str):
            lines.append(item)
            continue
        if not isinstance(item, dict):
            continue
        data = item.get("data") or item.get("line") or item.get("out") or ""
        if isinstance(data, str) and data:
            try:
                import base64

                decoded = base64.b64decode(data, validate=True).decode("utf-8", "replace")
                lines.append(decoded)
                continue
            except Exception:
                lines.append(data)
    return "\n".join(lines)


class WoodpeckerDriver(Driver):
    name = "woodpecker"

    def __init__(self, work: str, realistic_dir: str, forgejo: ForgejoDriver) -> None:
        self.work = work
        self.realistic_dir = realistic_dir
        self.forgejo = forgejo
        self.url = "http://127.0.0.1:8000"
        self.token = ""
        self.repo_id: int | None = None
        self.compose = os.path.join(realistic_dir, "compose", "woodpecker.yml")
        self.children = bench_compare.ChildProcs()
        self.cache_dir = core.WOODPECKER_HOST_CACHE

    def _headers(self) -> dict[str, str]:
        return {"Authorization": f"Bearer {self.token}"}

    def setup(self) -> None:
        from realistic import oauth

        os.makedirs(self.work, exist_ok=True)
        os.makedirs(self.cache_dir, exist_ok=True)
        self.forgejo.setup()
        client_id, client_secret = oauth.create_oauth_app(
            self.forgejo.url, self.forgejo.user, self.forgejo.password, self.url
        )
        os.environ["WOODPECKER_FORGEJO_CLIENT"] = client_id
        os.environ["WOODPECKER_FORGEJO_SECRET"] = client_secret
        os.environ.setdefault("WOODPECKER_AGENT_SECRET", os.urandom(16).hex())
        up = subprocess.run(
            ["docker", "compose", "-p", "lorx-bench-woodpecker", "-f", self.compose, "up", "-d"],
            capture_output=True,
            text=True,
            timeout=180,
        )
        if up.returncode != 0:
            raise RuntimeError(up.stderr or up.stdout)
        deadline = time.time() + 120
        while time.time() < deadline:
            try:
                urllib.request.urlopen(self.url, timeout=2)
                break
            except Exception:
                time.sleep(1)
        else:
            raise RuntimeError("woodpecker did not become healthy")
        self.token = oauth.login_and_token(
            woodpecker_url=self.url,
            forgejo_url=self.forgejo.url,
            username=self.forgejo.user,
            password=self.forgejo.password,
        )
        agent_bin = ensure_binary(
            "woodpecker-agent",
            os.path.join(self.work, "bin"),
            self._install_agent,
        )
        plugin_dir = os.path.join(self.work, "bin")
        os.makedirs(plugin_dir, exist_ok=True)
        if not which("plugin-git"):
            plugin_path = os.path.join(plugin_dir, "plugin-git")
            if not os.path.isfile(plugin_path):
                download(
                    "https://github.com/woodpecker-ci/plugin-git/releases/download/"
                    "2.12.1/linux-amd64_plugin-git",
                    plugin_path,
                )
            os.chmod(plugin_path, 0o755)
        env = os.environ.copy()
        real_home = os.environ.get("HOME") or os.path.expanduser("~")
        env["RUSTUP_HOME"] = os.environ.get("RUSTUP_HOME") or os.path.join(
            real_home, ".rustup"
        )
        env["PATH"] = os.pathsep.join(
            [
                plugin_dir,
                os.path.join(real_home, ".cargo", "bin"),
                "/usr/local/cargo/bin",
                env.get("PATH", ""),
            ]
        )
        env["WOODPECKER_SERVER"] = "127.0.0.1:9000"
        env["WOODPECKER_AGENT_SECRET"] = os.environ["WOODPECKER_AGENT_SECRET"]
        env["WOODPECKER_BACKEND"] = "local"
        env["WOODPECKER_MAX_WORKFLOWS"] = "4"
        env["WOODPECKER_BACKEND_LOCAL_PLUGIN_GIT_VERSION"] = "2.12.1"
        env["WOODPECKER_HEALTHCHECK"] = "false"
        env["WOODPECKER_AGENT_CONFIG_FILE"] = os.path.join(self.work, "agent.conf")
        env["HOME"] = os.path.join(self.work, "home")
        os.makedirs(env["HOME"], exist_ok=True)
        log_f = open(os.path.join(self.work, "agent.log"), "w", encoding="utf-8")
        self.children.start(
            [agent_bin],
            cwd=self.work,
            stdout=log_f,
            stderr=subprocess.STDOUT,
            env=env,
        )
        self._activate_repo()

    def _install_agent(self, dest: str) -> None:
        import tarfile

        tgz = dest + ".tgz"
        download(
            "https://github.com/woodpecker-ci/woodpecker/releases/download/"
            "v3.21.0/woodpecker-agent_linux_amd64.tar.gz",
            tgz,
        )
        with tarfile.open(tgz, "r:gz") as tar:
            member = None
            for item in tar.getmembers():
                if os.path.basename(item.name) == "woodpecker-agent":
                    member = item
                    break
            if member is None:
                raise RuntimeError("woodpecker-agent archive has no binary")
            extracted = tar.extractfile(member)
            if extracted is None:
                raise RuntimeError("could not extract woodpecker-agent")
            with open(dest, "wb") as out:
                out.write(extracted.read())

    def _activate_repo(self) -> None:
        repos = http_json(
            "GET",
            f"{self.url}/api/user/repos?all=true",
            headers=self._headers(),
        ) or []
        if isinstance(repos, dict):
            repos = repos.get("repos") or repos.get("data") or []
        for item in repos:
            name = item.get("name") or ""
            full = item.get("full_name") or ""
            if name == self.forgejo.repo or full.endswith("/" + self.forgejo.repo):
                remote_id = item.get("forge_remote_id") or item.get("id")
                activated = None
                try:
                    activated = http_json(
                        "POST",
                        f"{self.url}/api/repos?forge_remote_id={remote_id}",
                        headers=self._headers(),
                    )
                except RuntimeError:
                    activated = None
                repo_id = None
                if isinstance(activated, dict) and activated.get("id") is not None:
                    repo_id = activated.get("id")
                elif item.get("id") is not None:
                    repo_id = item.get("id")
                if repo_id is None:
                    listed = http_json(
                        "GET",
                        f"{self.url}/api/user/repos",
                        headers=self._headers(),
                    ) or []
                    if isinstance(listed, dict):
                        listed = listed.get("repos") or []
                    for active in listed:
                        aname = active.get("name") or ""
                        afull = active.get("full_name") or ""
                        if aname == self.forgejo.repo or afull.endswith("/" + self.forgejo.repo):
                            repo_id = active.get("id")
                            break
                if repo_id is None:
                    raise RuntimeError(f"woodpecker repo activate failed: {item}")
                self.repo_id = int(repo_id)
                return

    def run_workflow(
        self, repo_dir: str, shape: str, sha: str, timeout: float
    ) -> dict[str, Any]:
        t0 = time.perf_counter()
        remote = (
            f"http://{self.forgejo.user}:{self.forgejo.password}"
            f"@127.0.0.1:3300/{self.forgejo.user}/{self.forgejo.repo}.git"
        )
        remotes = run(["git", "remote"], cwd=repo_dir)
        if "forgejo" not in (remotes.stdout or "").split():
            bench_e2e.git(repo_dir, ["remote", "add", "forgejo", remote])
        bench_e2e.git(repo_dir, ["push", "-q", "-f", "forgejo", "HEAD:main"])
        wait_forgejo_sha(
            self.forgejo.url, self.forgejo.user, self.forgejo.repo, sha, self.forgejo.token
        )
        if self.repo_id is None:
            self._activate_repo()
        if self.repo_id is None:
            raise RuntimeError("woodpecker repo is not activated")
        created = http_json(
            "POST",
            f"{self.url}/api/repos/{self.repo_id}/pipelines",
            {"branch": "main"},
            headers=self._headers(),
        )
        number = (created or {}).get("number")
        deadline = time.time() + timeout
        detail: dict[str, Any] = {}
        while time.time() < deadline:
            detail = http_json(
                "GET",
                f"{self.url}/api/repos/{self.repo_id}/pipelines/{number}",
                headers=self._headers(),
            ) or {}
            status = str(detail.get("status") or "").lower()
            if status in ("success", "failure", "error", "killed"):
                break
            time.sleep(0.5)
        wall_ms = (time.perf_counter() - t0) * 1000.0
        logs: list[str] = []
        jobs: dict[str, str] = {}
        job_times: dict[str, Any] = {}
        workflows = detail.get("workflows") or detail.get("procs") or []
        steps: list[dict[str, Any]] = []
        for wf in workflows:
            children = wf.get("children") or wf.get("steps") or []
            if children:
                steps.extend(children)
            else:
                steps.append(wf)
        for step in steps:
            name = str(step.get("name") or step.get("pid") or step.get("id"))
            jobs[name] = str(step.get("state") or step.get("status") or "")
            job_times[name] = {
                "started": step.get("started") or step.get("started_at"),
                "finished": step.get("finished") or step.get("finished_at"),
            }
            sid = step.get("id") or step.get("pid")
            if sid is None or name == "clone":
                continue
            text = ""
            for _ in range(20):
                try:
                    payload = http_json(
                        "GET",
                        f"{self.url}/api/repos/{self.repo_id}/logs/{number}/{sid}",
                        headers=self._headers(),
                    )
                    text = _woodpecker_log_text(payload)
                except RuntimeError:
                    text = ""
                if "LORX_BENCH_VERIFY" in text:
                    break
                time.sleep(0.3)
            if text:
                logs.append(text)
        return {
            "ok": str(detail.get("status") or "").lower() == "success",
            "status": detail.get("status"),
            "wall_ms": wall_ms,
            "logs": "\n".join(logs),
            "jobs": jobs,
            "job_times": job_times,
            "run": number,
            "sha": sha,
        }

    def wipe_caches(self) -> None:
        if os.path.isdir(self.cache_dir):
            shutil.rmtree(self.cache_dir, ignore_errors=True)
        os.makedirs(self.cache_dir, exist_ok=True)

    def teardown(self) -> None:
        self.children.stop()
        subprocess.run(
            ["docker", "compose", "-p", "lorx-bench-woodpecker", "-f", self.compose, "down", "-v"],
            capture_output=True,
            text=True,
        )
