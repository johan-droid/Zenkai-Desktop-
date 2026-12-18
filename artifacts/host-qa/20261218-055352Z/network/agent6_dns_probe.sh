#!/usr/bin/env bash
# Agent 6 DNS resolution probe (read-only; no config changes)
set -u
HOSTS=(
  zenkaii.pages.dev
  zenkai-web.pages.dev
  zenkai.pages.dev
  graphql.anilist.co
  api.mangadex.org
  wcvazatblggnbnrguopj.supabase.co
  api.github.com
  api.jikan.moe
  kitsu.io
  www.animefillerlist.com
  v3-cinemeta.strem.io
  opensubtitles-v3.strem.io
  anibridge.eliasbenb.dev
  arm.haglund.dev
  api.themoviedb.org
  image.tmdb.org
  webpage-launchpad.lovable.app
  megaplay.buzz
)
echo "probe_utc=$(date -u +%Y-%m-%dT%H:%M:%SZ)"
echo "resolver_config_md5=$(md5sum /etc/resolv.conf | cut -d' ' -f1)"
for h in "${HOSTS[@]}"; do
  start=$(date +%s%3N)
  if out=$(getent ahosts "$h" 2>/dev/null | awk '{print $1}' | sort -u | head -4 | tr '\n' ',' ); then
    end=$(date +%s%3N)
    if [ -n "$out" ]; then
      echo "dns_ok host=$h ips=${out%,} elapsed_ms=$((end-start))"
    else
      echo "dns_nxdomain_or_fail host=$h elapsed_ms=$((end-start))"
    fi
  else
    end=$(date +%s%3N)
    echo "dns_fail host=$h elapsed_ms=$((end-start))"
  fi
done
