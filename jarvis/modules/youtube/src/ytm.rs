//! Native `music.youtube.com` (`WEB_REMIX` InnerTube) engine.
//!
//! Parses authentic YouTube Music shelves, continuations, explore hubs,
//! moods & genres, rich search suggestions, structured search results,
//! and full artist pages using the speaker's own HTTP client/proxy/cookies.

use crate::remote::{
    Remote, WEB_AGENT, YTM_VERSION, has_bearer, label, parse_duration_secs, post_ytm,
    post_ytm_auth, safe_thumb, valid_id, valid_playlist_id,
};
use reqwest::header::HeaderMap;
use serde_json::{Value, json};
use std::collections::HashSet;

fn ytm_context() -> Value {
    json!({
        "client": {
            "clientName": "WEB_REMIX",
            "clientVersion": YTM_VERSION,
            "hl": "ru",
            "gl": "RU"
        }
    })
}

async fn post_ytm_req(
    remote: &Remote,
    endpoint: &str,
    body: &Value,
    headers: HeaderMap,
) -> Result<Value, String> {
    let client = remote.host.client().await?;
    let data = if !headers.is_empty() && !has_bearer(&headers) {
        post_ytm_auth(
            &client,
            endpoint,
            body,
            headers,
            "67",
            YTM_VERSION,
            WEB_AGENT,
            &remote.host.data,
        )
        .await?
    } else {
        post_ytm(&client, endpoint, body).await?
    };
    remote.note_visitor(&data);
    Ok(data)
}

pub(crate) fn valid_artist_id(id: &str) -> bool {
    let s = id.trim();
    s.starts_with("UC")
        && (10..=64).contains(&s.len())
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
}

fn page_type_of(nav: &Value) -> &str {
    nav["browseEndpoint"]["browseEndpointContextSupportedConfigs"]
        ["browseEndpointContextMusicConfig"]["pageType"]
        .as_str()
        .unwrap_or("")
}

fn browse_id_of(nav: &Value) -> &str {
    nav["browseEndpoint"]["browseId"].as_str().unwrap_or("").trim()
}

fn best_thumb(node: &Value) -> String {
    let arr = node["thumbnail"]["musicThumbnailRenderer"]["thumbnail"]["thumbnails"]
        .as_array()
        .or_else(|| {
            node["thumbnailRenderer"]["musicThumbnailRenderer"]["thumbnail"]["thumbnails"]
                .as_array()
        })
        .or_else(|| node["musicThumbnailRenderer"]["thumbnail"]["thumbnails"].as_array());
    arr.into_iter()
        .flatten()
        .filter_map(|t| t["url"].as_str())
        .map(safe_thumb)
        .rfind(|u| !u.is_empty())
        .unwrap_or_default()
}

fn is_type_label(s: &str) -> bool {
    matches!(
        s.trim().to_lowercase().as_str(),
        "песня"
            | "композиция"
            | "трек"
            | "видео"
            | "клип"
            | "сингл"
            | "альбом"
            | "ep"
            | "плейлист"
            | "исполнитель"
            | "выпуск"
            | "подкаст"
            | "профиль"
            | "song"
            | "video"
            | "single"
            | "album"
            | "playlist"
            | "artist"
            | "episode"
            | "podcast"
            | "profile"
    )
}

fn is_metric_segment(s: &str) -> bool {
    let low = s.trim().to_lowercase();
    if low.len() == 4 && low.chars().all(|c| c.is_ascii_digit()) {
        if let Ok(y) = low.parse::<u32>() {
            if (1900..=2099).contains(&y) {
                return true;
            }
        }
    }
    [
        "прослуш",
        "просмотр",
        "слушател",
        "подписч",
        "views",
        "plays",
        "listeners",
        "subscribers",
    ]
    .iter()
    .any(|kw| low.contains(kw))
}

fn classify_browse(bid: &str, ptype: &str) -> Option<(&'static str, String)> {
    if bid.is_empty() {
        return None;
    }
    if ptype.contains("PODCAST") || ptype.contains("NON_MUSIC_AUDIO") {
        return None;
    }
    let clean = bid.strip_prefix("VL").unwrap_or(bid).trim();
    if matches!(
        ptype,
        "MUSIC_PAGE_TYPE_ARTIST" | "MUSIC_PAGE_TYPE_USER_CHANNEL"
    ) || clean.starts_with("UC")
    {
        if valid_artist_id(clean) {
            return Some(("artist", clean.to_string()));
        }
        return None;
    }
    if ptype == "MUSIC_PAGE_TYPE_ALBUM"
        || clean.starts_with("MPREb_")
        || clean.starts_with("OLAK5uy_")
    {
        if valid_playlist_id(clean) {
            return Some(("album", clean.to_string()));
        }
        return None;
    }
    if ptype == "MUSIC_PAGE_TYPE_PLAYLIST"
        || bid.starts_with("VL")
        || clean.starts_with("PL")
        || clean.starts_with("RDCLAK")
    {
        if valid_playlist_id(clean) {
            return Some(("playlist", clean.to_string()));
        }
        return None;
    }
    None
}

fn extract_runs_meta(runs_iter: impl Iterator<Item = Value>) -> (String, String, String, String) {
    let mut author = String::new();
    let mut artist_id = String::new();
    let mut album = String::new();
    let mut album_id = String::new();

    for run in runs_iter {
        let text = run["text"].as_str().unwrap_or("").trim();
        if text.is_empty() || text == "•" || text == "·" || text == "," || text == "&" {
            continue;
        }
        let nav = &run["navigationEndpoint"];
        let bid = browse_id_of(nav);
        let ptype = page_type_of(nav);
        if bid.is_empty() {
            continue;
        }
        if author.is_empty()
            && (ptype == "MUSIC_PAGE_TYPE_ARTIST" || bid.starts_with("UC"))
            && valid_artist_id(bid)
        {
            author = text.to_string();
            artist_id = bid.to_string();
        } else if album.is_empty()
            && (ptype == "MUSIC_PAGE_TYPE_ALBUM" || bid.starts_with("MPREb_"))
            && valid_playlist_id(bid.strip_prefix("VL").unwrap_or(bid))
        {
            album = text.to_string();
            album_id = bid.strip_prefix("VL").unwrap_or(bid).to_string();
        }
    }
    (author, artist_id, album, album_id)
}

pub(crate) fn parse_ytm_item(wrapper: &Value) -> Option<Value> {
    let (it, is_two_row) = if let Some(r) = wrapper.get("musicResponsiveListItemRenderer") {
        (r, false)
    } else if let Some(r) = wrapper.get("musicTwoRowItemRenderer") {
        (r, true)
    } else {
        return None;
    };

    let nav_direct = &it["navigationEndpoint"];
    let nav_title = if is_two_row {
        &it["title"]["runs"][0]["navigationEndpoint"]
    } else {
        &it["flexColumns"][0]["musicResponsiveListItemFlexColumnRenderer"]["text"]["runs"][0]
            ["navigationEndpoint"]
    };
    let primary_nav = if !browse_id_of(nav_direct).is_empty() {
        nav_direct
    } else if !browse_id_of(nav_title).is_empty() {
        nav_title
    } else if !nav_direct["watchEndpoint"]["videoId"].as_str().unwrap_or("").is_empty() {
        nav_direct
    } else {
        nav_title
    };

    let ptype = page_type_of(primary_nav);
    let bid = browse_id_of(primary_nav);
    if ptype.contains("PODCAST") || ptype.contains("NON_MUSIC_AUDIO") {
        return None;
    }

    let title = if is_two_row {
        label(&it["title"]).trim().to_string()
    } else {
        it["flexColumns"]
            .as_array()
            .and_then(|c| c.first())
            .map(|c| label(&c["musicResponsiveListItemFlexColumnRenderer"]["text"]).trim().to_string())
            .unwrap_or_default()
    };
    if title.is_empty() {
        return None;
    }

    let mut kind: &'static str;
    let id: String;
    if let Some((k, clean_id)) = classify_browse(bid, ptype) {
        kind = k;
        id = clean_id;
    } else {
        let vid = it["playlistItemData"]["videoId"]
            .as_str()
            .or_else(|| primary_nav["watchEndpoint"]["videoId"].as_str())
            .or_else(|| {
                it["overlay"]["musicItemThumbnailOverlayRenderer"]["content"]
                    ["musicPlayButtonRenderer"]["playNavigationEndpoint"]["watchEndpoint"]
                    ["videoId"]
                    .as_str()
            })
            .or_else(|| {
                it["thumbnailOverlay"]["musicItemThumbnailOverlayRenderer"]["content"]
                    ["musicPlayButtonRenderer"]["playNavigationEndpoint"]["watchEndpoint"]
                    ["videoId"]
                    .as_str()
            })
            .unwrap_or("")
            .trim();
        if !valid_id(vid) {
            return None;
        }
        id = vid.to_string();
        let vtype = primary_nav["watchEndpoint"]["watchEndpointMusicSupportedConfigs"]
            ["watchEndpointMusicConfig"]["musicVideoType"]
            .as_str()
            .unwrap_or("");
        kind = if vtype.contains("OMV") || vtype.contains("UGC") {
            "video"
        } else {
            "song"
        };
    }

    let (subtitle, mut author, artist_id, album, album_id, mut duration, mut plays) = if is_two_row {
        let sub_text = label(&it["subtitle"]).trim().to_string();
        let runs = it["subtitle"]["runs"].as_array().cloned().unwrap_or_default();
        let (a, aid, al, alid) = extract_runs_meta(runs.into_iter());
        (sub_text, a, aid, al, alid, String::new(), String::new())
    } else {
        let cols = it["flexColumns"].as_array();
        let sub_text = cols
            .and_then(|c| c.get(1))
            .map(|c| label(&c["musicResponsiveListItemFlexColumnRenderer"]["text"]).trim().to_string())
            .unwrap_or_default();
        let mut all_runs = Vec::new();
        if let Some(arr) = cols {
            for col in arr.iter().skip(1) {
                if let Some(runs) = col["musicResponsiveListItemFlexColumnRenderer"]["text"]["runs"].as_array() {
                    all_runs.extend(runs.iter().cloned());
                }
            }
        }
        let (a, aid, al, alid) = extract_runs_meta(all_runs.into_iter());
        let fixed_dur = it["fixedColumns"]
            .as_array()
            .and_then(|c| c.first())
            .map(|c| label(&c["musicResponsiveListItemFixedColumnRenderer"]["text"]).trim().to_string())
            .filter(|s| parse_duration_secs(s) > 0)
            .unwrap_or_default();
        (sub_text, a, aid, al, alid, fixed_dur, String::new())
    };

    if kind == "song" {
        let low_sub = subtitle.to_lowercase();
        if low_sub.starts_with("видео") || low_sub.starts_with("video") || low_sub.starts_with("клип") {
            kind = "video";
        }
    }

    for seg in subtitle.split('•').map(str::trim).filter(|s| !s.is_empty()) {
        if duration.is_empty() && parse_duration_secs(seg) > 0 {
            duration = seg.to_string();
            continue;
        }
        if plays.is_empty() && is_metric_segment(seg) && !(seg.len() == 4 && seg.chars().all(|c| c.is_ascii_digit())) {
            plays = seg.to_string();
            continue;
        }
        if author.is_empty()
            && kind != "artist"
            && !is_type_label(seg)
            && parse_duration_secs(seg) == 0
            && !is_metric_segment(seg)
        {
            author = seg.to_string();
        }
    }

    let mut thumb = best_thumb(it);
    if thumb.is_empty() && matches!(kind, "song" | "video") {
        thumb = format!("https://i.ytimg.com/vi/{id}/mqdefault.jpg");
    }

    Some(json!({
        "Kind": kind,
        "ID": id,
        "Title": title,
        "Author": author,
        "ArtistID": artist_id,
        "Album": album,
        "AlbumID": album_id,
        "Duration": duration,
        "Subtitle": subtitle,
        "Plays": plays,
        "Thumb": thumb,
    }))
}

fn color_hex_from_argb(val: u64) -> String {
    let rgb = val & 0x00FF_FFFF;
    if rgb == 0 {
        return String::new();
    }
    format!("#{rgb:06x}")
}

fn parse_category_button(wrapper: &Value) -> Option<Value> {
    let b = wrapper.get("musicNavigationButtonRenderer")?;
    let title = label(&b["buttonText"]).trim().to_string();
    let ep = &b["clickCommand"]["browseEndpoint"];
    let params = ep["params"].as_str().unwrap_or("").trim();
    if title.is_empty() || params.is_empty() {
        return None;
    }
    let color = b["solid"]["leftStripeColor"]
        .as_u64()
        .map(color_hex_from_argb)
        .unwrap_or_default();
    Some(json!({
        "Title": title,
        "Params": params,
        "BrowseID": ep["browseId"].as_str().unwrap_or("FEmusic_moods_and_genres_category"),
        "Color": color,
    }))
}

pub(crate) fn parse_shelves(section_list: &Value) -> (Vec<Value>, String) {
    let mut shelves = Vec::new();
    let continuation = section_list["continuations"]
        .as_array()
        .and_then(|a| a.first())
        .and_then(|c| c["nextContinuationData"]["continuation"].as_str())
        .unwrap_or("")
        .to_string();

    for sec in section_list["contents"].as_array().into_iter().flatten() {
        if let Some(sh) = sec.get("musicShelfRenderer") {
            let title = label(&sh["title"]).trim().to_string();
            let more_id = sh["bottomEndpoint"]["browseEndpoint"]["browseId"]
                .as_str()
                .map(|s| s.strip_prefix("VL").unwrap_or(s).trim())
                .filter(|s| valid_playlist_id(s))
                .unwrap_or("")
                .to_string();
            let more_params = sh["bottomEndpoint"]["searchEndpoint"]["params"]
                .as_str()
                .unwrap_or("")
                .to_string();
            let items: Vec<Value> = sh["contents"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(parse_ytm_item)
                .collect();
            if items.is_empty() {
                continue;
            }
            let track_count = items
                .iter()
                .filter(|it| matches!(it["Kind"].as_str(), Some("song" | "video")))
                .count();
            let kind = if track_count * 2 >= items.len() {
                "tracks"
            } else {
                "cards"
            };
            shelves.push(json!({
                "title": title,
                "subtitle": "",
                "kind": kind,
                "more_id": more_id,
                "more_params": more_params,
                "items": items,
            }));
        } else if let Some(sh) = sec.get("musicCarouselShelfRenderer") {
            let hdr = &sh["header"]["musicCarouselShelfBasicHeaderRenderer"];
            let title = label(&hdr["title"]).trim().to_string();
            let subtitle = label(&hdr["strapline"]).trim().to_string();
            let raw_items = sh["contents"].as_array();
            if raw_items.is_none_or(|a| a.is_empty()) {
                continue;
            }
            let raw_slice = raw_items.unwrap();
            if raw_slice
                .iter()
                .any(|x| x.get("musicNavigationButtonRenderer").is_some())
            {
                let cats: Vec<Value> = raw_slice.iter().filter_map(parse_category_button).collect();
                if !cats.is_empty() {
                    shelves.push(json!({
                        "title": title,
                        "subtitle": subtitle,
                        "kind": "categories",
                        "items": cats,
                    }));
                }
                continue;
            }
            let items: Vec<Value> = raw_slice.iter().filter_map(parse_ytm_item).collect();
            if items.is_empty() {
                continue;
            }
            let has_two_row = raw_slice
                .iter()
                .any(|x| x.get("musicTwoRowItemRenderer").is_some());
            let track_count = items
                .iter()
                .filter(|it| matches!(it["Kind"].as_str(), Some("song" | "video")))
                .count();
            let kind = if !has_two_row && track_count * 2 >= items.len() {
                "tracks"
            } else {
                "cards"
            };
            shelves.push(json!({
                "title": title,
                "subtitle": subtitle,
                "kind": kind,
                "items": items,
            }));
        } else if let Some(grid) = sec.get("gridRenderer") {
            let title = label(&grid["header"]["gridHeaderRenderer"]["title"])
                .trim()
                .to_string();
            let raw_slice = match grid["items"].as_array() {
                Some(a) if !a.is_empty() => a,
                _ => continue,
            };
            if raw_slice
                .iter()
                .any(|x| x.get("musicNavigationButtonRenderer").is_some())
            {
                let cats: Vec<Value> = raw_slice.iter().filter_map(parse_category_button).collect();
                if !cats.is_empty() {
                    shelves.push(json!({
                        "title": title,
                        "subtitle": "",
                        "kind": "categories",
                        "items": cats,
                    }));
                }
            } else {
                let items: Vec<Value> = raw_slice.iter().filter_map(parse_ytm_item).collect();
                if !items.is_empty() {
                    shelves.push(json!({
                        "title": title,
                        "subtitle": "",
                        "kind": "cards",
                        "items": items,
                    }));
                }
            }
        }
    }
    (shelves, continuation)
}

pub(crate) fn parse_suggest_rich(root: &Value) -> Value {
    let mut text_items = Vec::new();
    let mut seen_text = HashSet::new();
    let mut entities = Vec::new();
    let mut seen_ids = HashSet::new();

    for sec in root["contents"].as_array().into_iter().flatten() {
        for item in sec["searchSuggestionsSectionRenderer"]["contents"]
            .as_array()
            .into_iter()
            .flatten()
        {
            if let Some(renderer) = item
                .get("searchSuggestionRenderer")
                .or_else(|| item.get("historySuggestionRenderer"))
            {
                let text = if let Some(runs) = renderer["suggestion"]["runs"].as_array() {
                    runs.iter()
                        .filter_map(|r| r["text"].as_str())
                        .collect::<String>()
                } else {
                    label(&renderer["suggestion"])
                };
                let clean = text.split_whitespace().collect::<Vec<_>>().join(" ");
                if !clean.is_empty()
                    && text_items.len() < 6
                    && seen_text.insert(clean.to_lowercase())
                {
                    text_items.push(clean);
                }
            } else if entities.len() < 5
                && let Some(ent) = parse_ytm_item(item)
            {
                let key = format!(
                    "{}:{}",
                    ent["Kind"].as_str().unwrap_or(""),
                    ent["ID"].as_str().unwrap_or("")
                );
                if seen_ids.insert(key) {
                    entities.push(ent);
                }
            }
        }
    }
    json!({
        "items": text_items,
        "entities": entities,
    })
}

fn parse_top_card(card: &Value) -> Option<Value> {
    let title = label(&card["title"]).trim().to_string();
    if title.is_empty() {
        return None;
    }
    let subtitle = label(&card["subtitle"]).trim().to_string();
    let nav_title = &card["title"]["runs"][0]["navigationEndpoint"];
    let nav_tap = &card["onTap"];
    let nav = if !browse_id_of(nav_title).is_empty()
        || !nav_title["watchEndpoint"]["videoId"].as_str().unwrap_or("").is_empty()
    {
        nav_title
    } else {
        nav_tap
    };
    let bid = browse_id_of(nav);
    let ptype = page_type_of(nav);
    let (kind, id) = if let Some((k, cid)) = classify_browse(bid, ptype) {
        (k, cid)
    } else {
        let vid = nav["watchEndpoint"]["videoId"].as_str().unwrap_or("").trim();
        if !valid_id(vid) {
            return None;
        }
        let k = if subtitle.to_lowercase().starts_with("видео")
            || subtitle.to_lowercase().starts_with("video")
        {
            "video"
        } else {
            "song"
        };
        (k, vid.to_string())
    };
    let runs = card["subtitle"]["runs"].as_array().cloned().unwrap_or_default();
    let (mut author, artist_id, album, album_id) = extract_runs_meta(runs.into_iter());
    if author.is_empty() && kind != "artist" {
        for seg in subtitle.split('•').map(str::trim).filter(|s| !s.is_empty()) {
            if !is_type_label(seg) && parse_duration_secs(seg) == 0 && !is_metric_segment(seg) {
                author = seg.to_string();
                break;
            }
        }
    }
    let mut thumb = best_thumb(card);
    if thumb.is_empty() && matches!(kind, "song" | "video") {
        thumb = format!("https://i.ytimg.com/vi/{id}/mqdefault.jpg");
    }
    let sub_items: Vec<Value> = card["contents"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(parse_ytm_item)
        .collect();

    Some(json!({
        "Kind": kind,
        "ID": id,
        "Title": title,
        "Author": author,
        "ArtistID": artist_id,
        "Album": album,
        "AlbumID": album_id,
        "Subtitle": subtitle,
        "Thumb": thumb,
        "sub_items": sub_items,
    }))
}

pub(crate) fn parse_search_structured(root: &Value) -> Value {
    let sl = &root["contents"]["tabbedSearchResultsRenderer"]["tabs"][0]["tabRenderer"]["content"]
        ["sectionListRenderer"];
    let chips: Vec<Value> = sl["header"]["chipCloudRenderer"]["chips"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|c| {
            let chip = c.get("chipCloudChipRenderer")?;
            let text = label(&chip["text"]).trim().to_string();
            let params = chip["navigationEndpoint"]["searchEndpoint"]["params"]
                .as_str()
                .unwrap_or("")
                .trim();
            if text.is_empty() || params.is_empty() {
                return None;
            }
            Some(json!({ "label": text, "params": params }))
        })
        .collect();

    let mut top_result = Value::Null;
    for sec in sl["contents"].as_array().into_iter().flatten() {
        if let Some(card) = sec.get("musicCardShelfRenderer")
            && let Some(parsed) = parse_top_card(card)
        {
            top_result = parsed;
            break;
        }
    }

    let (mut shelves, _) = parse_shelves(sl);
    let mut flat_items = Vec::new();
    let mut seen = HashSet::new();
    if !top_result.is_null() {
        let key = format!(
            "{}:{}",
            top_result["Kind"].as_str().unwrap_or(""),
            top_result["ID"].as_str().unwrap_or("")
        );
        seen.insert(key);
        flat_items.push(top_result.clone());
    }
    for sh in &shelves {
        for it in sh["items"].as_array().into_iter().flatten() {
            let key = format!(
                "{}:{}",
                it["Kind"].as_str().unwrap_or(""),
                it["ID"].as_str().unwrap_or("")
            );
            if seen.insert(key) {
                flat_items.push(it.clone());
            }
        }
    }

    // WEB_REMIX "All" search often returns individual items wrapped in `itemSectionRenderer`
    // instead of `musicShelfRenderer`. Group those cleanly into typed shelves.
    let mut songs = Vec::new();
    let mut artists = Vec::new();
    let mut albums = Vec::new();
    let mut playlists = Vec::new();
    let mut videos = Vec::new();
    for sec in sl["contents"].as_array().into_iter().flatten() {
        if let Some(isec) = sec.get("itemSectionRenderer") {
            for item in isec["contents"].as_array().into_iter().flatten() {
                if let Some(parsed) = parse_ytm_item(item) {
                    let kind = parsed["Kind"].as_str().unwrap_or("");
                    let key = format!("{kind}:{}", parsed["ID"].as_str().unwrap_or(""));
                    if !seen.insert(key) {
                        continue;
                    }
                    flat_items.push(parsed.clone());
                    match kind {
                        "song" => songs.push(parsed),
                        "artist" => artists.push(parsed),
                        "album" => albums.push(parsed),
                        "playlist" => playlists.push(parsed),
                        "video" => videos.push(parsed),
                        _ => {}
                    }
                }
            }
        }
    }
    for (title, kind, list) in [
        ("Треки", "tracks", songs),
        ("Исполнители", "cards", artists),
        ("Альбомы", "cards", albums),
        ("Плейлисты", "cards", playlists),
        ("Видео", "tracks", videos),
    ] {
        if !list.is_empty() {
            shelves.push(json!({
                "title": title,
                "subtitle": "",
                "kind": kind,
                "items": list,
            }));
        }
    }

    json!({
        "top_result": top_result,
        "chips": chips,
        "shelves": shelves,
        "items": flat_items,
    })
}

pub(crate) fn parse_artist(artist_id: &str, root: &Value) -> Value {
    let hdr = root["header"]
        .get("musicImmersiveHeaderRenderer")
        .or_else(|| root["header"].get("musicVisualHeaderRenderer"))
        .unwrap_or(&Value::Null);
    let name = label(&hdr["title"]).trim().to_string();
    let description = label(&hdr["description"]).trim().to_string();
    let listeners = label(&hdr["monthlyListenerCount"]).trim().to_string();
    let subscribers = label(
        &hdr["subscriptionButton"]["subscribeButtonRenderer"]["subscriberCountText"],
    )
    .trim()
    .to_string();
    let thumb = best_thumb(hdr);
    let play_ep = &hdr["playButton"]["buttonRenderer"]["navigationEndpoint"]["watchEndpoint"];
    let radio_ep = &hdr["startRadioButton"]["buttonRenderer"]["navigationEndpoint"]["watchEndpoint"];
    let play_video_id = play_ep["videoId"].as_str().unwrap_or("").trim().to_string();
    let play_playlist_id = play_ep["playlistId"]
        .as_str()
        .unwrap_or("")
        .trim()
        .to_string();
    let radio_playlist_id = radio_ep["playlistId"]
        .as_str()
        .unwrap_or("")
        .trim()
        .to_string();

    let sl = &root["contents"]["singleColumnBrowseResultsRenderer"]["tabs"][0]["tabRenderer"]
        ["content"]["sectionListRenderer"];
    let (shelves, _) = parse_shelves(sl);
    let top_songs_playlist_id = shelves
        .first()
        .and_then(|s| s["more_id"].as_str())
        .unwrap_or("")
        .to_string();

    json!({
        "id": artist_id,
        "name": name,
        "description": description,
        "listeners": listeners,
        "subscribers": subscribers,
        "thumb": thumb,
        "play_video_id": play_video_id,
        "play_playlist_id": play_playlist_id,
        "radio_playlist_id": radio_playlist_id,
        "top_songs_playlist_id": top_songs_playlist_id,
        "shelves": shelves,
    })
}

impl Remote {
    pub async fn ytm_home(
        &self,
        continuation: Option<&str>,
        headers: HeaderMap,
    ) -> Result<Value, String> {
        let (endpoint, body) = if let Some(c) = continuation.map(str::trim).filter(|s| !s.is_empty())
        {
            let encoded = c
                .replace('%', "%25")
                .replace('+', "%2B")
                .replace('/', "%2F")
                .replace('=', "%3D");
            (
                format!("browse?ctoken={encoded}&continuation={encoded}&type=next"),
                json!({ "context": ytm_context() }),
            )
        } else {
            (
                "browse".to_string(),
                json!({
                    "context": ytm_context(),
                    "browseId": "FEmusic_home"
                }),
            )
        };
        let data = post_ytm_req(self, &endpoint, &body, headers).await?;
        let sl = if continuation.is_some_and(|s| !s.trim().is_empty()) {
            &data["continuationContents"]["sectionListContinuation"]
        } else {
            &data["contents"]["singleColumnBrowseResultsRenderer"]["tabs"][0]["tabRenderer"]
                ["content"]["sectionListRenderer"]
        };
        let (shelves, next_cont) = parse_shelves(sl);
        Ok(json!({
            "shelves": shelves,
            "continuation": next_cont,
        }))
    }

    pub async fn ytm_explore(
        &self,
        params: Option<&str>,
        headers: HeaderMap,
    ) -> Result<Value, String> {
        if let Some(p) = params.map(str::trim).filter(|s| !s.is_empty()) {
            let body = json!({
                "context": ytm_context(),
                "browseId": "FEmusic_moods_and_genres_category",
                "params": p
            });
            let data = post_ytm_req(self, "browse", &body, headers).await?;
            let title = label(&data["header"]["musicHeaderRenderer"]["title"])
                .trim()
                .to_string();
            let sl = &data["contents"]["singleColumnBrowseResultsRenderer"]["tabs"][0]
                ["tabRenderer"]["content"]["sectionListRenderer"];
            let (shelves, _) = parse_shelves(sl);
            return Ok(json!({
                "title": title,
                "params": p,
                "shelves": shelves,
            }));
        }

        let explore_body = json!({
            "context": ytm_context(),
            "browseId": "FEmusic_explore"
        });
        let mg_body = json!({
            "context": ytm_context(),
            "browseId": "FEmusic_moods_and_genres"
        });
        let (ex_res, mg_res) = tokio::join!(
            post_ytm_req(self, "browse", &explore_body, headers.clone()),
            post_ytm_req(self, "browse", &mg_body, headers)
        );
        let ex_data = ex_res?;
        let ex_sl = &ex_data["contents"]["singleColumnBrowseResultsRenderer"]["tabs"][0]
            ["tabRenderer"]["content"]["sectionListRenderer"];
        let (explore_shelves, _) = parse_shelves(ex_sl);

        let category_groups = if let Ok(mg_data) = mg_res {
            let mg_sl = &mg_data["contents"]["singleColumnBrowseResultsRenderer"]["tabs"][0]
                ["tabRenderer"]["content"]["sectionListRenderer"];
            parse_shelves(mg_sl).0
        } else {
            Vec::new()
        };

        Ok(json!({
            "shelves": explore_shelves,
            "category_groups": category_groups,
        }))
    }

    pub async fn ytm_artist(&self, artist_id: &str, headers: HeaderMap) -> Result<Value, String> {
        let id = artist_id.trim();
        if !valid_artist_id(id) {
            return Err("Неверный ID исполнителя".into());
        }
        let body = json!({
            "context": ytm_context(),
            "browseId": id
        });
        let data = post_ytm_req(self, "browse", &body, headers).await?;
        Ok(parse_artist(id, &data))
    }

    pub async fn ytm_suggest_rich(
        &self,
        query: &str,
        headers: HeaderMap,
    ) -> Result<Value, String> {
        let q = query.trim();
        if q.chars().count() < 2 {
            return Ok(json!({ "items": [], "entities": [] }));
        }
        let body = json!({
            "context": ytm_context(),
            "input": q
        });
        let data = post_ytm_req(self, "music/get_search_suggestions", &body, headers).await?;
        Ok(parse_suggest_rich(&data))
    }

    pub async fn ytm_search_structured(
        &self,
        query: &str,
        filter: &str,
        custom_params: Option<&str>,
        headers: HeaderMap,
    ) -> Result<Value, String> {
        let mapped_params: Option<&str> = match filter {
            "songs" | "video" => Some("EgWKAQIIAWoSEAUQBBADEAkQChAOEBUQEBAR"),
            "videos" => Some("EgWKAQIQAWoSEAUQBBADEAkQChAOEBUQEBAR"),
            "artists" => Some("EgWKAQIgAWoSEAUQBBADEAkQChAOEBUQEBAR"),
            "albums" => Some("EgWKAQIYAWoSEAUQBBADEAkQChAOEBUQEBAR"),
            "playlists" | "playlist" => Some("EgeKAQQoADgBahIQBRAEEAMQCRAKEA4QFRAQEBE="),
            "community_playlists" => Some("EgeKAQQoAEABahIQBRAEEAMQCRAKEA4QFRAQEBE="),
            _ => None,
        };
        let params = custom_params
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .or(mapped_params);
        let mut body = json!({
            "context": ytm_context(),
            "query": query.trim()
        });
        if let Some(p) = params {
            body["params"] = p.into();
        }
        let data = post_ytm_req(self, "search", &body, headers).await?;
        Ok(parse_search_structured(&data))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_russian_song_artist_and_album_without_confusion() {
        let song = json!({
            "musicResponsiveListItemRenderer": {
                "playlistItemData": { "videoId": "vGtaDvhSxaI" },
                "flexColumns": [
                    { "musicResponsiveListItemFlexColumnRenderer": { "text": { "runs": [{ "text": "Deutschland" }] } } },
                    { "musicResponsiveListItemFlexColumnRenderer": { "text": { "runs": [
                        { "text": "Композиция" },
                        { "text": " • " },
                        { "text": "Rammstein", "navigationEndpoint": { "browseEndpoint": {
                            "browseId": "UCs6GGpd9zvsYghuYe0VDFUQ",
                            "browseEndpointContextSupportedConfigs": { "browseEndpointContextMusicConfig": { "pageType": "MUSIC_PAGE_TYPE_ARTIST" } }
                        }}},
                        { "text": " • " },
                        { "text": "654 млн прослушиваний" }
                    ]}}}
                ],
                "fixedColumns": [
                    { "musicResponsiveListItemFixedColumnRenderer": { "text": { "runs": [{ "text": "5:23" }] } } }
                ]
            }
        });
        let p = parse_ytm_item(&song).unwrap();
        assert_eq!(p["Kind"], "song");
        assert_eq!(p["ID"], "vGtaDvhSxaI");
        assert_eq!(p["Author"], "Rammstein");
        assert_eq!(p["ArtistID"], "UCs6GGpd9zvsYghuYe0VDFUQ");
        assert_eq!(p["Duration"], "5:23");

        // Album with overlay videoId MUST remain Kind="album", never "song"
        let album = json!({
            "musicResponsiveListItemRenderer": {
                "navigationEndpoint": {
                    "browseEndpoint": {
                        "browseId": "MPREb_mutter123",
                        "browseEndpointContextSupportedConfigs": { "browseEndpointContextMusicConfig": { "pageType": "MUSIC_PAGE_TYPE_ALBUM" } }
                    }
                },
                "overlay": {
                    "musicItemThumbnailOverlayRenderer": {
                        "content": { "musicPlayButtonRenderer": { "playNavigationEndpoint": { "watchEndpoint": { "videoId": "KUZ7jG7BKE8" } } } }
                    }
                },
                "flexColumns": [
                    { "musicResponsiveListItemFlexColumnRenderer": { "text": { "runs": [{ "text": "Mutter" }] } } },
                    { "musicResponsiveListItemFlexColumnRenderer": { "text": { "runs": [{ "text": "Альбом • Rammstein • 2001" }] } } }
                ]
            }
        });
        let pa = parse_ytm_item(&album).unwrap();
        assert_eq!(pa["Kind"], "album");
        assert_eq!(pa["ID"], "MPREb_mutter123");
        assert_eq!(pa["Author"], "Rammstein");

        // Artist item
        let artist = json!({
            "musicResponsiveListItemRenderer": {
                "navigationEndpoint": {
                    "browseEndpoint": {
                        "browseId": "UCs6GGpd9zvsYghuYe0VDFUQ",
                        "browseEndpointContextSupportedConfigs": { "browseEndpointContextMusicConfig": { "pageType": "MUSIC_PAGE_TYPE_ARTIST" } }
                    }
                },
                "flexColumns": [
                    { "musicResponsiveListItemFlexColumnRenderer": { "text": { "runs": [{ "text": "Rammstein" }] } } },
                    { "musicResponsiveListItemFlexColumnRenderer": { "text": { "runs": [{ "text": "50,6 млн слушателей в месяц" }] } } }
                ]
            }
        });
        let par = parse_ytm_item(&artist).unwrap();
        assert_eq!(par["Kind"], "artist");
        assert_eq!(par["ID"], "UCs6GGpd9zvsYghuYe0VDFUQ");
    }

    #[test]
    fn parses_rich_suggest_and_shelves_continuation_and_color() {
        let suggest = json!({
            "contents": [
                {
                    "searchSuggestionsSectionRenderer": {
                        "contents": [
                            { "searchSuggestionRenderer": { "suggestion": { "runs": [{ "text": "rammstein" }] } } },
                            { "musicResponsiveListItemRenderer": {
                                "navigationEndpoint": { "browseEndpoint": {
                                    "browseId": "UCs6GGpd9zvsYghuYe0VDFUQ",
                                    "browseEndpointContextSupportedConfigs": { "browseEndpointContextMusicConfig": { "pageType": "MUSIC_PAGE_TYPE_ARTIST" } }
                                }},
                                "flexColumns": [
                                    { "musicResponsiveListItemFlexColumnRenderer": { "text": { "runs": [{ "text": "Rammstein" }] } } },
                                    { "musicResponsiveListItemFlexColumnRenderer": { "text": { "runs": [{ "text": "50,6 млн слушателей" }] } } }
                                ]
                            }}
                        ]
                    }
                }
            ]
        });
        let rs = parse_suggest_rich(&suggest);
        assert_eq!(rs["items"][0], "rammstein");
        assert_eq!(rs["entities"][0]["Kind"], "artist");

        let sl = json!({
            "continuations": [{ "nextContinuationData": { "continuation": "CONT_TOKEN_1" } }],
            "contents": [
                {
                    "gridRenderer": {
                        "header": { "gridHeaderRenderer": { "title": { "runs": [{ "text": "Жанры" }] } } },
                        "items": [
                            {
                                "musicNavigationButtonRenderer": {
                                    "buttonText": { "runs": [{ "text": "Рок" }] },
                                    "solid": { "leftStripeColor": 4294951424u64 },
                                    "clickCommand": { "browseEndpoint": { "browseId": "FEmusic_moods_and_genres_category", "params": "ggMPOg1uX123" } }
                                }
                            }
                        ]
                    }
                }
            ]
        });
        let (shelves, cont) = parse_shelves(&sl);
        assert_eq!(cont, "CONT_TOKEN_1");
        assert_eq!(shelves[0]["kind"], "categories");
        assert_eq!(shelves[0]["items"][0]["Title"], "Рок");
        assert_eq!(shelves[0]["items"][0]["Color"], "#ffc200");
    }

    #[test]
    fn groups_item_section_renderer_results_and_allows_mix_thumb_hosts() {
        assert_eq!(
            safe_thumb("https://music.youtube.com/image/mixart?r=123"),
            "https://music.youtube.com/image/mixart?r=123"
        );
        assert_eq!(
            safe_thumb("https://www.gstatic.com/youtube/media/ytm/images/pbg/mix.png"),
            "https://www.gstatic.com/youtube/media/ytm/images/pbg/mix.png"
        );
        assert_eq!(safe_thumb("https://evil.example.com/a.jpg"), "");

        let sr = json!({
            "contents": {
                "tabbedSearchResultsRenderer": {
                    "tabs": [{
                        "tabRenderer": {
                            "content": {
                                "sectionListRenderer": {
                                    "contents": [
                                        {
                                            "musicCardShelfRenderer": {
                                                "title": { "runs": [{ "text": "Rammstein", "navigationEndpoint": { "browseEndpoint": { "browseId": "UCs6GGpd9zvsYghuYe0VDFUQ", "browseEndpointContextSupportedConfigs": { "browseEndpointContextMusicConfig": { "pageType": "MUSIC_PAGE_TYPE_ARTIST" } } } } }] },
                                                "subtitle": { "runs": [{ "text": "Исполнитель • 50,6 млн слушателей" }] }
                                            }
                                        },
                                        {
                                            "itemSectionRenderer": {
                                                "contents": [{
                                                    "musicResponsiveListItemRenderer": {
                                                        "playlistItemData": { "videoId": "KUZ7jG7BKE8" },
                                                        "flexColumns": [
                                                            { "musicResponsiveListItemFlexColumnRenderer": { "text": { "runs": [{ "text": "Sonne" }] } } },
                                                            { "musicResponsiveListItemFlexColumnRenderer": { "text": { "runs": [{ "text": "Композиция • Rammstein" }] } } }
                                                        ]
                                                    }
                                                }]
                                            }
                                        },
                                        {
                                            "itemSectionRenderer": {
                                                "contents": [{
                                                    "musicResponsiveListItemRenderer": {
                                                        "navigationEndpoint": { "browseEndpoint": { "browseId": "MPREb_mutter123", "browseEndpointContextSupportedConfigs": { "browseEndpointContextMusicConfig": { "pageType": "MUSIC_PAGE_TYPE_ALBUM" } } } },
                                                        "flexColumns": [
                                                            { "musicResponsiveListItemFlexColumnRenderer": { "text": { "runs": [{ "text": "Mutter" }] } } },
                                                            { "musicResponsiveListItemFlexColumnRenderer": { "text": { "runs": [{ "text": "Альбом • Rammstein" }] } } }
                                                        ]
                                                    }
                                                }]
                                            }
                                        }
                                    ]
                                }
                            }
                        }
                    }]
                }
            }
        });
        let parsed = parse_search_structured(&sr);
        assert_eq!(parsed["top_result"]["Kind"], "artist");
        let titles: Vec<&str> = parsed["shelves"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|s| s["title"].as_str())
            .collect();
        assert_eq!(titles, vec!["Треки", "Альбомы"]);
        assert_eq!(parsed["items"].as_array().unwrap().len(), 3);
    }
}
