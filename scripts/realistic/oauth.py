"""Script the Forgejo OAuth login Woodpecker needs. No browser."""

from __future__ import annotations

import base64
import html.parser
import http.cookiejar
import json
import re
import urllib.error
import urllib.parse
import urllib.request
from typing import Any


class _FormParser(html.parser.HTMLParser):
    def __init__(self) -> None:
        super().__init__()
        self.fields: dict[str, str] = {}
        self._in_form = False

    def handle_starttag(self, tag: str, attrs: list[tuple[str, str | None]]) -> None:
        ad = {k: v or "" for k, v in attrs}
        if tag == "form":
            self._in_form = True
        if self._in_form and tag == "input":
            name = ad.get("name")
            if name:
                self.fields[name] = ad.get("value", "")


class _NoRedirect(urllib.request.HTTPRedirectHandler):
    def redirect_request(self, req, fp, code, msg, headers, newurl):  # noqa: ANN001
        return None


class Session:
    def __init__(self) -> None:
        self.jar = http.cookiejar.CookieJar()
        self.opener = urllib.request.build_opener(
            urllib.request.HTTPCookieProcessor(self.jar),
            _NoRedirect,
        )

    def request(
        self,
        method: str,
        url: str,
        data: bytes | None = None,
        headers: dict[str, str] | None = None,
        timeout: float = 30.0,
    ) -> tuple[int, str, dict[str, str]]:
        hdrs = dict(headers or {})
        req = urllib.request.Request(url, data=data, headers=hdrs, method=method)
        try:
            with self.opener.open(req, timeout=timeout) as resp:
                body = resp.read().decode("utf-8", "replace")
                return resp.status, body, dict(resp.headers)
        except urllib.error.HTTPError as e:
            body = e.read().decode("utf-8", "replace")
            return e.code, body, dict(e.headers)


def create_oauth_app(
    forgejo_url: str, username: str, password: str, woodpecker_url: str
) -> tuple[str, str]:
    auth = base64.b64encode(f"{username}:{password}".encode()).decode()
    redirect = woodpecker_url.rstrip("/") + "/authorize"
    payload = json.dumps(
        {
            "name": "woodpecker-bench",
            "confidential_client": True,
            "redirect_uris": [redirect],
        }
    ).encode()
    req = urllib.request.Request(
        forgejo_url.rstrip("/") + "/api/v1/user/applications/oauth2",
        data=payload,
        headers={
            "Authorization": f"Basic {auth}",
            "Content-Type": "application/json",
            "Accept": "application/json",
        },
        method="POST",
    )
    with urllib.request.urlopen(req, timeout=30) as resp:
        body = json.loads(resp.read().decode())
    client_id = body.get("client_id")
    client_secret = body.get("client_secret")
    if not client_id or not client_secret:
        raise RuntimeError(f"Forgejo OAuth app create failed: {body}")
    return str(client_id), str(client_secret)


def _csrf_from(body: str, fields: dict[str, str]) -> str:
    if fields.get("_csrf"):
        return fields["_csrf"]
    match = re.search(r'name="_csrf"\s+value="([^"]+)"', body)
    if match:
        return match.group(1)
    match = re.search(r'csrfToken:\s*[\'"]([^\'"]+)', body)
    return match.group(1) if match else ""


def login_and_token(
    *,
    woodpecker_url: str,
    forgejo_url: str,
    username: str,
    password: str,
) -> str:
    """Drive the OAuth authorization-code flow and return a Woodpecker API token."""
    sess = Session()
    login_url = forgejo_url.rstrip("/") + "/user/login"
    status, body, _ = sess.request("GET", login_url)
    parser = _FormParser()
    parser.feed(body)
    csrf = _csrf_from(body, parser.fields)
    form = {"user_name": username, "password": password}
    if csrf:
        form["_csrf"] = csrf
    status, _, _ = sess.request(
        "POST",
        login_url,
        data=urllib.parse.urlencode(form).encode(),
        headers={"Content-Type": "application/x-www-form-urlencoded"},
    )
    if status not in (200, 302, 303):
        raise RuntimeError(f"Forgejo login failed with HTTP {status}")

    status, body, headers = sess.request("GET", woodpecker_url.rstrip("/") + "/authorize")
    location = headers.get("Location") or headers.get("location")
    if status in (301, 302, 303, 307) and location:
        authorize_url = urllib.parse.urljoin(woodpecker_url, location)
    else:
        authorize_url = forgejo_url.rstrip("/") + "/login/oauth/authorize"

    status, body, headers = sess.request("GET", authorize_url)
    location = headers.get("Location") or headers.get("location") or ""
    if status == 200 and ("oauth" in body.lower() or "grant" in body.lower()):
        parser = _FormParser()
        parser.feed(body)
        fields = parser.fields
        fields["granted"] = "true"
        post = urllib.parse.urlencode(fields).encode()
        status, body, headers = sess.request(
            "POST",
            forgejo_url.rstrip("/") + "/login/oauth/grant",
            data=post,
            headers={"Content-Type": "application/x-www-form-urlencoded"},
        )
        location = headers.get("Location") or headers.get("location") or ""

    hops = 0
    callback = location
    while callback and hops < 8:
        hops += 1
        status, body, headers = sess.request("GET", callback)
        nxt = headers.get("Location") or headers.get("location")
        if status in (301, 302, 303, 307) and nxt:
            callback = urllib.parse.urljoin(callback, nxt)
            continue
        break

    status, body, _ = sess.request("GET", woodpecker_url.rstrip("/") + "/web-config.js")
    csrf = ""
    match = re.search(
        r'WOODPECKER_CSRF\s*=\s*["\']([^"\']+)', body, flags=re.IGNORECASE
    )
    if not match:
        match = re.search(
            r'csrf["\']?\s*[:=]\s*["\']([^"\']+)', body, flags=re.IGNORECASE
        )
    if match:
        csrf = match.group(1)
    token_headers = {"Accept": "application/json"}
    if csrf:
        token_headers["X-CSRF-TOKEN"] = csrf
    status, body, _ = sess.request(
        "POST",
        woodpecker_url.rstrip("/") + "/api/user/token",
        data=b"",
        headers=token_headers,
    )
    token = body.strip().strip('"')
    if status >= 400 or not token or token.startswith("{"):
        try:
            parsed = json.loads(body)
            token = parsed.get("token") or parsed.get("access_token") or ""
        except json.JSONDecodeError:
            token = ""
    if not token:
        raise RuntimeError(
            "Woodpecker OAuth login did not yield an API token; "
            f"last status {status}: {body[:300]}"
        )
    return token
