use zenkai_api::anime_stream::{
    parse_servers_response_json, parse_stream_response_json, parse_subtitles_array,
};
use zenkai_api::manga::{
    normalize_manga_source, parse_manga_chapters_json, parse_manga_home_json, MANGA_SOURCES,
};
use zenkai_api::movies::{parse_movie_details, parse_movie_stream_response, parse_tmdb_page};
use zenkai_api::novel::{normalize_novel_source, parse_novel_home_json, NOVEL_SOURCES};

const BASE: &str = "https://zenkaii.pages.dev";

#[test]
fn anime_providers_megaplay_flixcloud_acdn_vidstream_parse_and_error_handling() {
    let srvs = parse_servers_response_json(&serde_json::json!({
        "servers": [
            { "id": "megaplay", "label": "MegaPlay", "sub": true, "dub": true },
            { "id": "flixcloud", "label": "FlixCloud", "sub": true, "dub": true },
            { "id": "acdn", "label": "ACDN", "sub": true, "dub": true },
            { "id": "vidstream", "label": "VidStream", "sub": true, "dub": false }
        ]
    }));
    assert_eq!(srvs.len(), 4);

    for provider in ["megaplay", "flixcloud", "acdn", "vidstream"] {
        let ok_payload = serde_json::json!({
            "success": true,
            "server": provider,
            "audio": "sub",
            "streamUrl": format!("/proxy?url=https%3A%2F%2Fcdn.example.com%2F{provider}%2Fmaster.m3u8"),
            "rawStreamUrl": format!("https://cdn.example.com/{provider}/master.m3u8"),
            "referer": "https://megaplay.buzz/",
            "subtitles": [
                { "file": "/proxy?url=https%3A%2F%2Fcdn.example.com%2Fen.vtt", "label": "English", "default": true }
            ],
            "intro": { "start": 90.0, "end": 180.0 },
            "outro": { "start": 1250.0, "end": 1340.0 }
        });
        let parsed = parse_stream_response_json(&ok_payload, BASE, provider, "sub")
            .expect("valid stream response must parse");
        assert!(parsed.stream_url.starts_with(BASE));
        assert_eq!(parsed.subtitles.len(), 1);
        assert!(parsed.intro.is_some());

        // Shield 401 / Rate Limit 429 / Error JSON must surface explicit error instead of fake success
        let err_payload = serde_json::json!({
            "error": "Verification required",
            "code": "SHIELD_VERIFICATION_REQUIRED"
        });
        assert!(parse_stream_response_json(&err_payload, BASE, provider, "sub").is_err());

        // Missing streamUrl must fail
        let empty_payload = serde_json::json!({ "success": true });
        assert!(parse_stream_response_json(&empty_payload, BASE, provider, "sub").is_err());
    }
}

#[test]
fn movies_providers_tmdb_moviebox_and_opensubtitles_parse_and_filter() {
    let tmdb_list = serde_json::json!({
        "results": [
            { "id": 27205, "media_type": "movie", "title": "Inception", "poster_path": "/p.jpg", "backdrop_path": "/b.jpg", "release_date": "2010-07-16", "vote_average": 8.4, "overview": "Dreams", "genre_ids": [28] },
            { "id": 1396, "media_type": "tv", "name": "Breaking Bad", "poster_path": "/bb.jpg", "first_air_date": "2008-01-20", "vote_average": 8.9, "overview": "Chem", "genre_ids": [18] }
        ]
    });
    let items = parse_tmdb_page(&tmdb_list, "movie");
    assert_eq!(items.len(), 2);
    assert_eq!(items[0].media_type, "movie");
    assert_eq!(items[1].media_type, "tv");

    let tv_det = serde_json::json!({
        "id": 1396,
        "name": "Breaking Bad",
        "poster_path": "/bb.jpg",
        "first_air_date": "2008-01-20",
        "vote_average": 8.9,
        "overview": "Chem",
        "seasons": [
            { "season_number": 0, "name": "Specials", "episode_count": 5 },
            { "season_number": 1, "name": "Season 1", "episode_count": 7 }
        ],
        "external_ids": { "imdb_id": "tt0903747" }
    });
    let det = parse_movie_details(&tv_det, "tv").unwrap();
    assert_eq!(det.seasons.len(), 1);
    assert_eq!(det.seasons[0].season_number, 1);

    let mb_ok = serde_json::json!({
        "success": true,
        "server": "moviebox",
        "streams": [
            { "quality": "1080p", "format": "MP4", "streamUrl": "https://cdn.example.com/movie.mp4", "downloadUrl": "https://cdn.example.com/dl.mp4" }
        ],
        "subtitles": [
            { "label": "English", "url": "https://subs5.strem.io/en.srt" },
            { "label": "Bad", "url": "http://127.0.0.1/evil.srt" }
        ]
    });
    let ms = parse_movie_stream_response(&mb_ok, BASE, "moviebox").unwrap();
    assert_eq!(ms.streams.len(), 1);
    assert_eq!(ms.subtitles.len(), 1);
    assert_eq!(ms.subtitles[0].label, "English");

    let mb_err = serde_json::json!({ "success": false, "error": "Upstream unavailable" });
    assert!(parse_movie_stream_response(&mb_err, BASE, "moviebox").is_err());

    let subs = parse_subtitles_array(
        &serde_json::json!([
            { "url": "https://subs5.strem.io/en.vtt", "lang": "eng" },
            { "url": "file:///etc/passwd", "lang": "bad" }
        ]),
        BASE,
    );
    assert_eq!(subs.len(), 1);
}

#[test]
fn all_six_manga_providers_normalize_and_parse_chapters() {
    assert_eq!(MANGA_SOURCES.len(), 6);
    for (id, _) in MANGA_SOURCES {
        assert_eq!(normalize_manga_source(id), *id);
        let home = parse_manga_home_json(
            &serde_json::json!({
                "trending": [{ "id": "m1", "title": "Berserk", "poster": "https://cdn.example.com/b.jpg" }],
                "latest": [{ "id": "m2", "title": "Bad", "poster": "http://10.0.0.1/bad.jpg" }],
                "newRelease": []
            }),
            id,
        );
        assert_eq!(home.trending.len(), 1);
        assert_eq!(home.trending[0].source, *id);
        assert!(home.latest[0].poster.is_none());

        let chs = parse_manga_chapters_json(
            &serde_json::json!({
                "chapters": [{ "chapterId": "c1", "number": "1", "title": "Awakening" }]
            }),
            id,
        );
        assert_eq!(chs.len(), 1);
        assert_eq!(chs[0].source, *id);
    }
}

#[test]
fn all_four_novel_providers_normalize_and_parse_shelves() {
    assert_eq!(NOVEL_SOURCES.len(), 4);
    for (id, _) in NOVEL_SOURCES {
        assert_eq!(normalize_novel_source(id), *id);
        let home = parse_novel_home_json(
            &serde_json::json!({
                "rankings": [{ "slug": "n1", "title": "ORV", "cover": "/proxy?url=https%3A%2F%2Fcdn.example.com%2Forv.jpg" }],
                "popular": [{ "slug": "n2", "title": "Bad", "cover": "file:///etc/shadow" }],
                "latest": []
            }),
            BASE,
            id,
        );
        assert_eq!(home.rankings.len(), 1);
        assert!(home.rankings[0].cover.as_deref().unwrap().starts_with(BASE));
        assert!(home.popular[0].cover.is_none());
    }
}
