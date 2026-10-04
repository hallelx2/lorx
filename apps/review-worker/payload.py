#!/usr/bin/env python3
"""Builds request bodies for the review Worker from this git repository.

  payload.py commit <sha>        the files <sha> changed, before and after
  payload.py tree <ref> [limit]  every file a language pack reads at <ref>, as added files

Prints JSON to stdout.
"""

import json
import subprocess
import sys

EXTENSIONS = (".rs", ".ts", ".tsx", ".js", ".mjs", ".jsx", ".sql")


def git(*args: str) -> str:
    return subprocess.run(["git", *args], check=True, capture_output=True, text=True).stdout


def show(ref: str, path: str) -> str | None:
    r = subprocess.run(["git", "show", f"{ref}:{path}"], capture_output=True, text=True)
    return r.stdout if r.returncode == 0 else None


def read(path: str) -> bool:
    name = path.rsplit("/", 1)[-1]
    return (path.endswith(EXTENSIONS) and not path.endswith(".d.ts")) or name == "openapi.json"


def commit(sha: str) -> dict:
    files = []
    for path in git("diff", "--name-only", f"{sha}^", sha).split():
        if read(path):
            files.append({"path": path, "before": show(f"{sha}^", path), "after": show(sha, path)})
    return {"files": files}


def tree(ref: str, limit: int | None) -> dict:
    paths = [p for p in git("ls-tree", "-r", "--name-only", ref).split("\n") if p and read(p)]
    paths = [p for p in paths if "/fixtures/" not in p and "node_modules" not in p]
    if limit:
        paths = paths[:limit]
    return {"files": [{"path": p, "after": show(ref, p)} for p in paths]}


if __name__ == "__main__":
    kind = sys.argv[1]
    body = commit(sys.argv[2]) if kind == "commit" else tree(sys.argv[2], int(sys.argv[3]) if len(sys.argv) > 3 else None)
    json.dump(body, sys.stdout)
