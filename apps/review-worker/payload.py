#!/usr/bin/env python3
"""Builds request bodies for the review Worker from this git repository.

  payload.py commit <sha>        the files <sha> changed, before and after
  payload.py tree <ref> [limit]  every file a language pack reads at <ref>, as added files

Prints JSON to stdout.
"""

import json
import subprocess
import sys

# Kept in step with each pack's `handles` in crates/lorx-review/src/lang.
EXTENSIONS = (".rs", ".ts", ".mts", ".cts", ".tsx", ".js", ".mjs", ".cjs", ".jsx", ".sql")
OPENAPI = ("openapi.json", "swagger.json")


def git(*args: str) -> str:
    return subprocess.run(["git", *args], check=True, capture_output=True, text=True).stdout


def show(ref: str, path: str) -> str | None:
    r = subprocess.run(["git", "show", f"{ref}:{path}"], capture_output=True, text=True)
    return r.stdout if r.returncode == 0 else None


def read(path: str) -> bool:
    name = path.rsplit("/", 1)[-1]
    code = path.endswith(EXTENSIONS) and not path.endswith(".d.ts")
    return code or name in OPENAPI or name.endswith(".openapi.json")


def commit(sha: str) -> dict:
    files = []
    # Without rename detection a rename is a deletion plus an addition, which is what the
    # Worker must see; NUL-separated so paths with spaces survive.
    changed = git("diff", "--name-only", "--no-renames", "-z", f"{sha}^", sha)
    for path in filter(None, changed.split("\0")):
        if read(path):
            files.append({"path": path, "before": show(f"{sha}^", path), "after": show(sha, path)})
    return {"files": files}


def tree(ref: str, limit: int | None) -> dict:
    listed = git("ls-tree", "-r", "-z", "--name-only", ref).split("\0")
    paths = [p for p in listed if p and read(p)]
    paths = [p for p in paths if "/fixtures/" not in p and "node_modules" not in p]
    if limit:
        paths = paths[:limit]
    return {"files": [{"path": p, "after": show(ref, p)} for p in paths]}


if __name__ == "__main__":
    kind = sys.argv[1]
    body = commit(sys.argv[2]) if kind == "commit" else tree(sys.argv[2], int(sys.argv[3]) if len(sys.argv) > 3 else None)
    json.dump(body, sys.stdout)
