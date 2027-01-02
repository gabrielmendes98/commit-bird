"""Read-only release smoke test. Does not follow redirects or supply credentials."""
import argparse
from http.client import HTTPConnection, HTTPSConnection
import json
import re
import sys
from urllib.parse import urlsplit


def probe(origin, environment, revision):
    target = urlsplit(origin)
    local = environment == "local"
    if (target.scheme != ("http" if local else "https") or not target.hostname
            or target.username is not None or origin != f"{target.scheme}://{target.netloc}"
            or (local and target.hostname != "127.0.0.1")
            or (not re.fullmatch("[0-9a-f]{40}", revision) and not (local and revision == "local"))):
        raise ValueError("Invalid target")

    def get(path, status, mime=None):
        conn = (HTTPConnection if local else HTTPSConnection)(target.hostname, target.port, timeout=8)
        try:
            conn.request("GET", path, headers={"X-Commit-Bird-Version": "1"})
            response = conn.getresponse()
            data = response.read(65537)
            if (response.status != status or len(data) > 65536
                    or (mime and response.headers.get_content_type() != mime)
                    or "no-store" not in response.headers.get("Cache-Control", "")):
                raise ValueError("Unexpected response")
            return data
        finally:
            conn.close()

    get("/health", 204)
    get("/ready", 204)
    deployment = json.loads(get("/v1/deployment", 200, "application/json"))
    if deployment != dict(version=1, environment=environment, origin=origin, revision=revision):
        raise ValueError("Wrong deployment")
    if b'account.js' not in get("/account", 200, "text/html"):
        raise ValueError("Missing account page")
    get("/v1/session", 401, "application/json")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("environment", choices=("local", "staging", "production"))
    parser.add_argument("origin")
    parser.add_argument("revision")
    args = parser.parse_args()
    try:
        probe(args.origin, args.environment, args.revision)
    except Exception:
        sys.exit("Deployment verification failed. Check the expected revision, origin and readiness.")
    print(f"Verified {args.environment} readiness and account routes at {args.revision}")
