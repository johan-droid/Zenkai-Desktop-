#!/usr/bin/env bash
# Agent 6 HTTP/TLS reachability probe — read-only GET/HEAD/one public GraphQL query.
# No credentials are sent except the candidate's public default barrier header where noted (redacted from output).
set -u
OUT_TMP=/tmp/hostqa-agent6-http
mkdir -p "$OUT_TMP"
UA="Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/124.0.0.0 Safari/537.36"
# Candidate's compile-time default barrier header (public constant in repo source); used only to probe candidate's real API path.
BARRIER="$(grep -o 'zenkai-barrier-apk-[^"]*' src/shared/config.ts | head -1)"
probe() {
  local label="$1" method="$2" url="$3" extra="${4:-}"
  local body="$OUT_TMP/$label.body" hdr="$OUT_TMP/$label.hdr"
  local ts; ts=$(date -u +%Y-%m-%dT%H:%M:%SZ)
  local -a args=(-sS -X "$method" --max-time 25 --connect-timeout 6
    -A "$UA" -D "$hdr" -o "$body"
    -w 'http_code=%{http_code} remote_ip=%{remote_ip} dns_ms=%{time_namelookup} connect_ms=%{time_connect} tls_ms=%{time_appconnect} total_ms=%{time_total} ssl_verify=%{ssl_verify_result} size=%{size_download} ctype=%{content_type}')
  if [ -n "$extra" ]; then
    # shellcheck disable=SC2206
    args+=($extra)
  fi
  local metrics rc
  metrics=$(curl "${args[@]}" "$url" 2>"$OUT_TMP/$label.err"); rc=$?
  local snippet
  snippet=$(head -c 220 "$body" 2>/dev/null | tr '\r\n' ' ' | tr -d '\000' | sed -E 's/(sb_publishable_|eyJ)[A-Za-z0-9._-]+/[REDACTED]/g; s/(access_token|refresh_token|token|apikey|api_key)"?:"?[^" ,}]+/\1=[REDACTED]/gi')
  local err; err=$(head -c 160 "$OUT_TMP/$label.err" | tr '\r\n' ' ')
  echo "[$ts] label=$label method=$method url=$url curl_exit=$rc $metrics server=$(grep -i '^server:' "$hdr" 2>/dev/null | tail -1 | tr -d '\r' | cut -d' ' -f2- | cut -c1-40) snippet=\"${snippet}\" err=\"${err}\""
}
# Candidate headers: X-Zenkai-Embed + public barrier token, redacted in log line.
zargs() { printf '%s\n' "-H X-Zenkai-Embed:1 -H X-Zenkai-Barrier:${BARRIER} -H Referer:https://zenkaii.pages.dev/"; }

echo "probe_utc=$(date -u +%Y-%m-%dT%H:%M:%SZ) host=$(hostname) kernel=$(uname -sr)"
echo "# 1. Primary upstream (Zenkai web API on Cloudflare Pages)"
probe zenkaii_api_root_readonly GET "https://zenkaii.pages.dev/api" "$(zargs)"
probe zenkaii_app_release GET "https://zenkaii.pages.dev/api/app/release" "$(zargs)"
probe zenkaii_api_no_auth GET "https://zenkaii.pages.dev/api/app/release" ""
probe zenkaii_stream_readonly GET "https://zenkaii.pages.dev/api/stream?id=21&ep=1&server=megaplay&audio=sub" "$(zargs)"
echo "# 2. Fallback upstream"
probe zenkaiweb_api_root GET "https://zenkai-web.pages.dev/api" ""
probe zenkaiweb_root GET "https://zenkai-web.pages.dev/" ""
probe zenkai_web_manifest GET "https://zenkaii.pages.dev/renderer/manifest.json" ""
probe zenkaipages_renderer_manifest GET "https://zenkai.pages.dev/renderer/manifest.json" ""
echo "# 3. Third-party public endpoints referenced by code"
probe anilist_graphql_get GET "https://graphql.anilist.co/" ""
probe anilist_graphql_query POST "https://graphql.anilist.co/" "-H Content-Type:application/json --data-binary {\"query\":\"{Media(id:21,type:ANIME){id title{romaji}}}\"}"
probe mangadex_search GET "https://api.mangadex.org/manga?limit=1&title=one%20piece" ""
probe supabase_health GET "https://wcvazatblggnbnrguopj.supabase.co/auth/v1/health" ""
probe supabase_rest_no_key GET "https://wcvazatblggnbnrguopj.supabase.co/rest/v1/community_posts?select=id&limit=1" ""
probe github_releases GET "https://api.github.com/repos/johan-droid/Zenkai-Desktop-/releases?per_page=1" ""
probe jikan_anime GET "https://api.jikan.moe/v4/anime?limit=1" ""
probe kitsu_anime GET "https://kitsu.io/api/edge/anime?page%5Blimit%5D=1" ""
probe animefillerlist_head HEAD "https://www.animefillerlist.com/shows/one-piece" ""
probe cinemeta_manifest GET "https://v3-cinemeta.strem.io/manifest.json" ""
probe opensubs_manifest GET "https://opensubtitles-v3.strem.io/manifest.json" ""
probe anibridge_mapping GET "https://anibridge.eliasbenb.dev/api/mappings?source.descriptor=anilist:21" ""
probe arm_ids GET "https://arm.haglund.dev/api/v2/ids?source=anilist&id=21" ""
probe tmdb_config_no_key GET "https://api.themoviedb.org/3/configuration" ""
probe tmdb_image_head HEAD "https://image.tmdb.org/t/p/w92/" ""
probe lovable_proxy_root GET "https://webpage-launchpad.lovable.app/api/public/proxy" ""
probe megaplay_root GET "https://megaplay.buzz/" ""
