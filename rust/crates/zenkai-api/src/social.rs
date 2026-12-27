use crate::anime_stream::zenkai_api_base;
use crate::{
    safe_http_client, search_anilist, search_manga_source, search_movies_tmdb,
    search_novels_source, AnimeSummary, MangaEntry, MovieItem, NovelItem, SUPABASE_ANON_KEY,
    SUPABASE_URL,
};
use anyhow::Result;
use serde::{Deserialize, Serialize};
use zenkai_core::assert_safe_url;

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct UnifiedSearchResults {
    pub query: String,
    pub anime: Vec<AnimeSummary>,
    pub movies: Vec<MovieItem>,
    pub manga: Vec<MangaEntry>,
    pub novels: Vec<NovelItem>,
    #[serde(default)]
    pub anime_error: Option<String>,
    #[serde(default)]
    pub movies_error: Option<String>,
    #[serde(default)]
    pub manga_error: Option<String>,
    #[serde(default)]
    pub novels_error: Option<String>,
}

pub async fn unified_search_all(query: &str) -> UnifiedSearchResults {
    let q = query.trim().to_string();
    if q.is_empty() {
        return UnifiedSearchResults::default();
    }
    let (anime_res, movies_res, manga_res, novel_res) = tokio::join!(
        search_anilist(&q, "ANIME", 10),
        search_movies_tmdb(&q, None),
        search_manga_source("mangadex", &q),
        search_novels_source("lnori", &q),
    );
    let _ = zenkai_api_base();
    UnifiedSearchResults {
        query: q,
        anime_error: anime_res.as_ref().err().map(|e| e.to_string()),
        movies_error: movies_res.as_ref().err().map(|e| e.to_string()),
        manga_error: manga_res.as_ref().err().map(|e| e.to_string()),
        novels_error: novel_res.as_ref().err().map(|e| e.to_string()),
        anime: anime_res.unwrap_or_default(),
        movies: movies_res.unwrap_or_default(),
        manga: manga_res.unwrap_or_default(),
        novels: novel_res.unwrap_or_default(),
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RankedUser {
    pub id: String,
    pub username: String,
    pub display_name: String,
    pub avatar_url: Option<String>,
    pub frame: Option<String>,
    pub level: u32,
    pub total_xp: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UserProfile {
    pub id: String,
    pub username: String,
    pub display_name: String,
    pub bio: String,
    pub avatar_url: Option<String>,
    pub banner_url: Option<String>,
    pub frame: Option<String>,
    pub level: u32,
    pub total_xp: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CommunityComment {
    pub id: String,
    pub post_id: String,
    pub username: String,
    pub content: String,
    pub created_at: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DirectMessage {
    pub id: String,
    pub sender_id: String,
    pub receiver_id: String,
    pub content: String,
    pub read: bool,
    pub created_at: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AnilistRemoteEntry {
    pub media_id: u64,
    pub media_type: String,
    pub title: String,
    pub list_status: String,
    pub progress: u32,
}

pub fn parse_leaderboard_json(rows: &[serde_json::Value]) -> Vec<RankedUser> {
    rows.iter()
        .filter_map(|r| {
            let id = r["id"].as_str()?.to_string();
            let username = r["username"].as_str()?.to_string();
            Some(RankedUser {
                id,
                username: username.clone(),
                display_name: r["display_name"]
                    .as_str()
                    .filter(|s| !s.is_empty())
                    .unwrap_or(&username)
                    .to_string(),
                avatar_url: r["avatar_url"].as_str().map(ToString::to_string),
                frame: r["frame"].as_str().map(ToString::to_string),
                level: r["level"].as_u64().unwrap_or(1) as u32,
                total_xp: r["total_xp"].as_u64().unwrap_or(0),
            })
        })
        .collect()
}

pub async fn fetch_leaderboard() -> Result<Vec<RankedUser>> {
    let url = format!("{SUPABASE_URL}/rest/v1/profiles");
    assert_safe_url(&url).await?;
    let client = safe_http_client(12)?;
    let rows: Vec<serde_json::Value> = crate::resilience::send_get_resilient(2, || {
        client
            .get(&url)
            .header("apikey", SUPABASE_ANON_KEY)
            .header("Authorization", format!("Bearer {SUPABASE_ANON_KEY}"))
            .query(&[
                (
                    "select",
                    "id,username,display_name,avatar_url,frame,level,total_xp",
                ),
                ("username", "not.is.null"),
                ("total_xp", "gt.0"),
                ("order", "total_xp.desc"),
                ("limit", "50"),
            ])
    })
    .await?
    .error_for_status()?
    .json()
    .await?;
    Ok(parse_leaderboard_json(&rows))
}

pub async fn fetch_public_profile(handle: &str) -> Result<Option<UserProfile>> {
    let clean = handle.trim().trim_start_matches('@').to_lowercase();
    if clean.is_empty() {
        return Ok(None);
    }
    let url = format!("{SUPABASE_URL}/rest/v1/profiles");
    assert_safe_url(&url).await?;
    let client = safe_http_client(12)?;
    let rows: Vec<serde_json::Value> = crate::resilience::send_get_resilient(2, || {
        client
            .get(&url)
            .header("apikey", SUPABASE_ANON_KEY)
            .header("Authorization", format!("Bearer {SUPABASE_ANON_KEY}"))
            .query(&[
                (
                    "select",
                    "id,username,display_name,bio,avatar_url,banner_url,frame,level,total_xp",
                ),
                ("username", &format!("ilike.{clean}")),
                ("limit", "1"),
            ])
    })
    .await?
    .error_for_status()?
    .json()
    .await?;
    Ok(rows.into_iter().next().and_then(|r| {
        let id = r["id"].as_str()?.to_string();
        let username = r["username"].as_str()?.to_string();
        Some(UserProfile {
            id,
            username: username.clone(),
            display_name: r["display_name"]
                .as_str()
                .filter(|s| !s.is_empty())
                .unwrap_or(&username)
                .to_string(),
            bio: r["bio"].as_str().unwrap_or("").to_string(),
            avatar_url: r["avatar_url"].as_str().map(ToString::to_string),
            banner_url: r["banner_url"].as_str().map(ToString::to_string),
            frame: r["frame"].as_str().map(ToString::to_string),
            level: r["level"].as_u64().unwrap_or(1) as u32,
            total_xp: r["total_xp"].as_u64().unwrap_or(0),
        })
    }))
}

pub async fn update_supabase_profile(
    access_token: &str,
    user_id: &str,
    display_name: &str,
    bio: &str,
    frame: &str,
) -> Result<()> {
    let tok = access_token.trim();
    anyhow::ensure!(!tok.is_empty(), "Sign in to Supabase first");
    let url = format!("{SUPABASE_URL}/rest/v1/profiles");
    assert_safe_url(&url).await?;
    let client = safe_http_client(12)?;
    client
        .post(&url)
        .header("apikey", SUPABASE_ANON_KEY)
        .header("Prefer", "resolution=merge-duplicates")
        .bearer_auth(tok)
        .json(&serde_json::json!({
            "id": user_id,
            "display_name": display_name.trim(),
            "bio": bio.trim(),
            "frame": frame.trim(),
        }))
        .send()
        .await?
        .error_for_status()?;
    Ok(())
}

pub async fn sync_ascension_to_cloud(
    access_token: &str,
    user_id: &str,
    level: u32,
    total_xp: u64,
) -> Result<()> {
    let tok = access_token.trim();
    anyhow::ensure!(!tok.is_empty(), "Sign in to Supabase first");
    let url = format!("{SUPABASE_URL}/rest/v1/profiles");
    assert_safe_url(&url).await?;
    let client = safe_http_client(12)?;
    client
        .patch(&url)
        .header("apikey", SUPABASE_ANON_KEY)
        .bearer_auth(tok)
        .query(&[("id", format!("eq.{user_id}"))])
        .json(&serde_json::json!({
            "level": level,
            "total_xp": total_xp,
        }))
        .send()
        .await?
        .error_for_status()?;
    Ok(())
}

pub async fn like_community_post(access_token: &str, post_id: &str, next_likes: u64) -> Result<()> {
    let tok = access_token.trim();
    anyhow::ensure!(!tok.is_empty(), "Sign in to Supabase to like posts");
    let url = format!("{SUPABASE_URL}/rest/v1/community_posts");
    assert_safe_url(&url).await?;
    let client = safe_http_client(12)?;
    client
        .patch(&url)
        .header("apikey", SUPABASE_ANON_KEY)
        .bearer_auth(tok)
        .query(&[("id", format!("eq.{post_id}"))])
        .json(&serde_json::json!({ "likes": next_likes }))
        .send()
        .await?
        .error_for_status()?;
    Ok(())
}

pub async fn fetch_post_comments(post_id: &str) -> Result<Vec<CommunityComment>> {
    let url = format!("{SUPABASE_URL}/rest/v1/community_comments");
    assert_safe_url(&url).await?;
    let client = safe_http_client(12)?;
    let rows: Vec<serde_json::Value> = crate::resilience::send_get_resilient(2, || {
        client
            .get(&url)
            .header("apikey", SUPABASE_ANON_KEY)
            .header("Authorization", format!("Bearer {SUPABASE_ANON_KEY}"))
            .query(&[
                ("select", "id,post_id,username,content,created_at"),
                ("post_id", &format!("eq.{post_id}")),
                ("order", "created_at.asc"),
                ("limit", "40"),
            ])
    })
    .await?
    .error_for_status()?
    .json()
    .await?;
    Ok(rows
        .into_iter()
        .filter_map(|c| {
            Some(CommunityComment {
                id: c["id"].as_str()?.to_string(),
                post_id: c["post_id"].as_str().unwrap_or(post_id).to_string(),
                username: c["username"].as_str().unwrap_or("User").to_string(),
                content: c["content"].as_str()?.to_string(),
                created_at: c["created_at"].as_str().unwrap_or("").to_string(),
            })
        })
        .collect())
}

pub async fn create_post_comment(
    access_token: &str,
    post_id: &str,
    username: &str,
    content: &str,
) -> Result<()> {
    let tok = access_token.trim();
    anyhow::ensure!(!tok.is_empty(), "Sign in to Supabase before commenting");
    let clean_content = content.trim();
    anyhow::ensure!(!clean_content.is_empty(), "Comment cannot be empty");
    let url = format!("{SUPABASE_URL}/rest/v1/community_comments");
    assert_safe_url(&url).await?;
    let client = safe_http_client(12)?;
    client
        .post(&url)
        .header("apikey", SUPABASE_ANON_KEY)
        .bearer_auth(tok)
        .json(&serde_json::json!({
            "post_id": post_id,
            "username": if username.trim().is_empty() { "Zenkai User" } else { username.trim() },
            "content": clean_content,
        }))
        .send()
        .await?
        .error_for_status()?;
    Ok(())
}

pub async fn fetch_direct_messages(
    access_token: &str,
    my_id: &str,
    partner_id: &str,
) -> Result<Vec<DirectMessage>> {
    let tok = access_token.trim();
    anyhow::ensure!(!tok.is_empty(), "Sign in to Supabase for Direct Messages");
    let url = format!("{SUPABASE_URL}/rest/v1/direct_messages");
    assert_safe_url(&url).await?;
    let client = safe_http_client(12)?;
    let filter = format!(
        "or(and(sender_id.eq.{my_id},receiver_id.eq.{partner_id}),and(sender_id.eq.{partner_id},receiver_id.eq.{my_id}))"
    );
    let rows: Vec<serde_json::Value> = crate::resilience::send_get_resilient(2, || {
        client
            .get(&url)
            .header("apikey", SUPABASE_ANON_KEY)
            .bearer_auth(tok)
            .query(&[
                ("select", "id,sender_id,receiver_id,content,read,created_at"),
                ("or", filter.as_str()),
                ("order", "created_at.asc"),
                ("limit", "60"),
            ])
    })
    .await?
    .error_for_status()?
    .json()
    .await?;
    Ok(rows
        .into_iter()
        .filter_map(|m| {
            Some(DirectMessage {
                id: m["id"].as_str()?.to_string(),
                sender_id: m["sender_id"].as_str()?.to_string(),
                receiver_id: m["receiver_id"].as_str()?.to_string(),
                content: m["content"].as_str()?.to_string(),
                read: m["read"].as_bool().unwrap_or(false),
                created_at: m["created_at"].as_str().unwrap_or("").to_string(),
            })
        })
        .collect())
}

pub async fn send_direct_message(
    access_token: &str,
    sender_id: &str,
    receiver_id: &str,
    content: &str,
) -> Result<()> {
    let tok = access_token.trim();
    anyhow::ensure!(!tok.is_empty(), "Sign in to Supabase to send messages");
    let text = content.trim();
    anyhow::ensure!(!text.is_empty(), "Message cannot be empty");
    let url = format!("{SUPABASE_URL}/rest/v1/direct_messages");
    assert_safe_url(&url).await?;
    let client = safe_http_client(12)?;
    client
        .post(&url)
        .header("apikey", SUPABASE_ANON_KEY)
        .bearer_auth(tok)
        .json(&serde_json::json!({
            "sender_id": sender_id,
            "receiver_id": receiver_id,
            "content": text,
        }))
        .send()
        .await?
        .error_for_status()?;
    Ok(())
}

pub async fn fetch_anilist_user_watchlist(
    token: &str,
    user_id: u64,
) -> Result<Vec<AnilistRemoteEntry>> {
    let endpoint = "https://graphql.anilist.co";
    assert_safe_url(endpoint).await?;
    let query = r#"
      query ($uid: Int) {
        anime: MediaListCollection(userId: $uid, type: ANIME) {
          lists { entries { status progress media { id type title { english romaji } } } }
        }
        manga: MediaListCollection(userId: $uid, type: MANGA) {
          lists { entries { status progress media { id type title { english romaji } } } }
        }
      }
    "#;
    let client = safe_http_client(15)?;
    let resp: serde_json::Value = client
        .post(endpoint)
        .bearer_auth(token.trim())
        .json(&serde_json::json!({ "query": query, "variables": { "uid": user_id } }))
        .send()
        .await?
        .error_for_status()?
        .json()
        .await?;
    let mut out = Vec::new();
    for key in ["anime", "manga"] {
        if let Some(lists) = resp["data"][key]["lists"].as_array() {
            for l in lists {
                if let Some(entries) = l["entries"].as_array() {
                    for e in entries {
                        let m = &e["media"];
                        let Some(mid) = m["id"].as_u64() else {
                            continue;
                        };
                        let status = match e["status"].as_str().unwrap_or("PLANNING") {
                            "CURRENT" => "WATCHING",
                            "COMPLETED" => "COMPLETED",
                            "PAUSED" => "PAUSED",
                            "DROPPED" => "DROPPED",
                            _ => "PLANNING",
                        }
                        .to_string();
                        out.push(AnilistRemoteEntry {
                            media_id: mid,
                            media_type: m["type"].as_str().unwrap_or("ANIME").to_string(),
                            title: m["title"]["english"]
                                .as_str()
                                .or_else(|| m["title"]["romaji"].as_str())
                                .unwrap_or("Untitled")
                                .to_string(),
                            list_status: status,
                            progress: e["progress"].as_u64().unwrap_or(0) as u32,
                        });
                    }
                }
            }
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_leaderboard_and_profile_rows() {
        let rows = vec![serde_json::json!({
            "id": "u-1",
            "username": "sungjinwoo",
            "display_name": "Shadow Monarch",
            "level": 42,
            "total_xp": 8900
        })];
        let lb = parse_leaderboard_json(&rows);
        assert_eq!(lb.len(), 1);
        assert_eq!(lb[0].display_name, "Shadow Monarch");
        assert_eq!(lb[0].level, 42);
    }
}
