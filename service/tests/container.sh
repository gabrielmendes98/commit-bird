#!/usr/bin/env bash
# Disposable GitHub Actions PostgreSQL service on a Linux runner.
set -euo pipefail
image=commit-bird-api:"$GITHUB_SHA"
docker build --tag "$image" .
# Keep fixture values out of the build context and do not forward host secrets.
db=container_rehearsal
psql -h 127.0.0.1 -U postgres -c "CREATE DATABASE $db"
args=(--network host -e BIRD_ENV=local -e PORT=18787 -e BIRD_ORIGIN=http://127.0.0.1:18787
      -e PGPASSWORD -e BIRD_DATABASE_URL=postgresql://postgres@127.0.0.1:5432/$db
      -e BIRD_PROVIDER=fixture -e BIRD_SUPABASE_URL=http://127.0.0.1:1
      -e BIRD_SUPABASE_PUBLISHABLE_KEY=fixture-public -e BIRD_SUPABASE_SECRET_KEY=fixture-admin
      -e BIRD_SPEECH_KEY=fixture-speech -e BIRD_INCLUDED_SECONDS=60
      -e BIRD_SPEECH_BUDGET_SECONDS=0 -e BIRD_REVISION="$GITHUB_SHA")
if docker run --rm "${args[@]}" "$image" commit-bird-api --check-database; then
    echo "An empty database passed readiness" >&2
    exit 1
fi
docker run --rm "${args[@]}" "$image" commit-bird-api --prepare-deploy
docker run --rm "${args[@]}" "$image" commit-bird-api --check-database
id=$(docker run --detach "${args[@]}" "$image")
trap 'docker rm -f "$id" >/dev/null' EXIT
curl --fail --retry 10 --retry-connrefused --retry-delay 1 http://127.0.0.1:18787/ready
python3 ops/probe.py local http://127.0.0.1:18787 "$GITHUB_SHA"
