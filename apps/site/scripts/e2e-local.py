#!/usr/bin/env python3
"""A throwaway local Lorx for the Actions e2e (scripts/e2e-actions.mjs): a server config, an
account, a repository with demo workflows (a pass, a slow job, a failure, a dependant, a second
workflow and a broken one) plus two without, a push token and a runner registration token.

Everything lives in verify-out/e2e-local/ (gitignored). Secrets are written to 0600 files there
and never printed.

  python3 scripts/e2e-local.py config     # write lorx.toml (and a key, once)
  lorx serve --config verify-out/e2e-local/lorx.toml > verify-out/e2e-local/server.log 2>&1 &
  python3 scripts/e2e-local.py account    # the account, its repositories, the demo workflows
  python3 scripts/e2e-local.py push       # a new commit to the demo repository (fresh runs)
  python3 scripts/e2e-local.py tokens     # a push token and a one-time runner token
  LORX_API_ORIGIN=http://127.0.0.1:4090 bun run dev -p 4052 &
  python3 scripts/e2e-local.py env        # prints the environment for e2e-actions.mjs (names
                                          # of files, not their secrets), as shell assignments
"""
import http.cookiejar
import json
import os
import re
import secrets
import subprocess
import sys
import time
import urllib.error
import urllib.request

SITE_DIR = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
DIR = os.path.join(SITE_DIR, "verify-out", "e2e-local")
DEMO = os.path.join(DIR, "demo")
API = "http://127.0.0.1:4090/api/v1"
HOST = "http://127.0.0.1:4090"
USER, EMAIL = "ci-demo", "ci-demo@example.test"

CI = """# Demo CI for the Actions e2e: a pass, a slow job to watch live, a failure, and a job that
# does not run because one it needs failed.
fail_fast: false

lint: echo lint passed with 0 warnings

build:
  needs: [lint]
  steps:
    - name: compile
      run: |
        for i in 1 2 3 4 5 6 7 8 9 10 11 12; do echo "   Compiling crate-$i v0.1.0"; sleep 1; done
        echo "    Finished release profile in 12.0s"
    - name: size
      run: echo "binary is 7.8 MB"

test:
  needs: [lint]
  steps:
    - name: unit tests
      run: |
        echo "running 3 tests"
        echo "test planner::levels ... ok"
        echo "test planner::cycles ... ok"
        echo "test runner::lease ... FAILED"
        echo "error: 1 test failed"
        exit 1

package:
  needs: [build, test]
  run: echo "packaging"
"""
DOCS = 'site:\n  steps:\n    - name: build docs\n      run: echo "built 18 pages"\n'
BROKEN = "check:\n  needs: [nothing-by-this-name]\n  runs: echo \"a typo'd key\"\n"
ASKPASS = '#!/bin/sh\ncase "$1" in\n  Username*) echo ci-demo ;;\n  *) cat "$(dirname "$0")/pat" ;;\nesac\n'

jar = http.cookiejar.CookieJar()
opener = urllib.request.build_opener(urllib.request.HTTPCookieProcessor(jar))
csrf = {"v": None}


def call(method, path, body=None, headers=None):
    h = {"content-type": "application/json", **(headers or {})}
    if method != "GET" and csrf["v"]:
        h["x-csrf-token"] = csrf["v"]
    req = urllib.request.Request(API + path, data=json.dumps(body).encode() if body is not None else None, method=method, headers=h)
    try:
        with opener.open(req) as r:
            raw = r.read()
            return r.status, (json.loads(raw) if raw else None)
    except urllib.error.HTTPError as e:
        raw = e.read()
        try:
            return e.code, (json.loads(raw) if raw else None)
        except ValueError:
            return e.code, None


def secret(name, value=None):
    p = os.path.join(DIR, name)
    if value is None:
        return open(p).read()
    with open(p, "w") as f:
        f.write(value)
    os.chmod(p, 0o600)


def refresh_csrf():
    _, b = call("GET", "/auth/csrf")
    csrf["v"] = b["token"]


def signin():
    refresh_csrf()
    s, _ = call("POST", "/auth/signin", {"username_or_email": USER, "password": secret("password")})
    if s != 200:
        sys.exit(f"sign-in answered {s}")
    refresh_csrf()


def stepped():
    _, b = call("POST", "/auth/step-up", {"password": secret("password")})
    return {"x-lorx-step-up": b["step_up_id"]}


def git(*args):
    env = {**os.environ, "GIT_ASKPASS": os.path.join(DIR, "askpass.sh"), "GIT_TERMINAL_PROMPT": "0"}
    subprocess.run(["git", "-C", DEMO, *args], check=True, env=env)


def write(path, text, mode=0o644):
    os.makedirs(os.path.dirname(path), exist_ok=True)
    with open(path, "w") as f:
        f.write(text)
    os.chmod(path, mode)


def main(mode):
    os.makedirs(DIR, exist_ok=True)
    if mode == "config":
        if not os.path.exists(os.path.join(DIR, "key")):
            secret("key", secrets.token_hex(32))
        write(
            os.path.join(DIR, "lorx.toml"),
            f'listen = "127.0.0.1:4090"\ndata_dir = "{DIR}/data"\npublic_url = "{HOST}"\n'
            f'web_url = "http://localhost:4052"\nsecret_key = "{secret("key")}"\n\n[auth]\ncookie_secure = false\nbreach_check = false\n',
            0o600,
        )
        print(f"wrote {DIR}/lorx.toml")
    elif mode == "account":
        password = secrets.token_urlsafe(18) + "Aa1!"
        secret("password", password)
        refresh_csrf()
        s, _ = call("POST", "/auth/signup", {"kind": "personal", "name": "CI Demo", "username": USER, "email": EMAIL, "password": password, "plan": "free", "accept_terms": True})
        print("signup", s)
        code = None
        for _ in range(40):
            text = re.sub(r"\x1b\[[0-9;]*m", "", open(os.path.join(DIR, "server.log"), errors="replace").read())
            hits = re.findall(r"to=" + re.escape(EMAIL) + r" subject=(\d{6})", text)
            if hits:
                code = hits[-1]
                break
            time.sleep(0.5)
        s, _ = call("POST", "/auth/verify-email", {"email": EMAIL, "code": code})
        print("verify", s)
        refresh_csrf()
        for name in ("demo", "notes", "website"):
            s, _ = call("POST", "/repos", {"name": name, "visibility": "private"})
            print("repo", name, s)
        write(os.path.join(DEMO, ".lorx/actions/ci.yml"), CI)
        write(os.path.join(DEMO, ".lorx/actions/docs.yml"), DOCS)
        write(os.path.join(DEMO, ".lorx/actions/broken.yml"), BROKEN)
        write(os.path.join(DIR, "askpass.sh"), ASKPASS, 0o755)
        subprocess.run(["git", "init", "-q", "-b", "main", DEMO], check=True)
        main("tokens")
        git("add", "-A")
        git("-c", "user.name=CI Demo", "-c", f"user.email={EMAIL}", "commit", "-qm", "ci: demo workflows")
        git("push", "-q", f"http://{USER}@127.0.0.1:4090/{USER}/demo.git", "main")
        print("pushed the demo workflows")
    elif mode == "push":
        write(os.path.join(DEMO, ".lorx/actions/ci.yml"), CI)
        with open(os.path.join(DEMO, "NOTES"), "a") as f:
            f.write(f"{time.time()}\n")
        git("add", "-A")
        git("-c", "user.name=CI Demo", "-c", f"user.email={EMAIL}", "commit", "-qm", "docs: notes")
        git("push", "-q", f"http://{USER}@127.0.0.1:4090/{USER}/demo.git", "main")
        print("pushed a new commit")
    elif mode == "tokens":
        signin()
        s, b = call("POST", "/user/tokens", {"name": f"e2e push {time.time():.0f}", "expires_in_days": 7, "repo_scope": "all_mine", "permissions": {"code": "write", "runs": "write", "create_repos": True}}, stepped())
        print("push token", s)
        secret("pat", b["secret"])
        s, b = call("POST", "/user/runners/registration-token", {}, stepped())
        print("runner registration token", s)
        secret("rr", b["token"])
    elif mode == "env":
        # Names of files only: the shell reads the secrets into variables itself.
        print(
            f'SITE=http://localhost:4052 LORX_E2E_USERNAME={USER} LORX_E2E_PASSWORD="$(cat {DIR}/password)" '
            f'E2E_REPO={USER}/demo LORX_RUNNER_TOKEN="$(cat {DIR}/rr)" LORX_HOST={HOST}'
        )
    else:
        sys.exit(__doc__)


if __name__ == "__main__":
    main(sys.argv[1] if len(sys.argv) > 1 else "")
