use crate::remote::{AccountProfile, Remote, TV_AGENT, WEB_VERSION};
use jarvis_home_common::{Host, now, random, save, text};
use reqwest::header::{AUTHORIZATION, COOKIE, HeaderMap, HeaderValue};
use serde_json::{Value, json};
use std::{
    fs,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};
use tokio::{sync::Mutex as AsyncMutex, task::JoinHandle};

const CLIENT: &str = "861556708454-d6dlm3lh05idd8npek18k6be8ba3oc68.apps.googleusercontent.com";
const KEY: &str = "SboVhoG9s0rNafixCSGGKXAT"; // gitleaks:allow -- public YouTube TV client identifier
pub const COOKIES: &str = "youtube_cookies.txt";

#[derive(Default)]
struct Login {
    code: String,
    url: String,
    error: String,
    task: Option<JoinHandle<()>>,
}

pub struct Account {
    host: Arc<Host>,
    flow: Mutex<Login>,
    token: AsyncMutex<Option<(Instant, String, String)>>,
    profile: AsyncMutex<Option<(Instant, AccountProfile)>>,
}

impl Account {
    pub fn new(host: Arc<Host>) -> Self {
        Self {
            host,
            flow: Mutex::default(),
            token: AsyncMutex::default(),
            profile: AsyncMutex::default(),
        }
    }

    pub async fn clear_profile_cache(&self) {
        *self.profile.lock().await = None;
    }

    pub async fn state(&self, remote: &Remote) -> Result<Value, String> {
        let auth = self.host.config().await?["auth"].clone();
        let refresh = text(&auth["refresh"]);
        let mut name = text(&auth["name"]);
        let mut handle = text(&auth["handle"]);
        let mut email = text(&auth["email"]);
        let signed_in = !refresh.is_empty();
        let needs_lookup =
            (name.is_empty() || name == "Аккаунт Google") || (handle.is_empty() && email.is_empty());
        if (signed_in && needs_lookup) || (!signed_in && self.has_cookies()) {
            let cached = {
                let guard = self.profile.lock().await;
                guard.as_ref().and_then(|(at, profile)| {
                    let ttl = if profile.is_empty() {
                        Duration::from_secs(60)
                    } else {
                        Duration::from_secs(1800)
                    };
                    (at.elapsed() < ttl).then(|| profile.clone())
                })
            };
            let resolved = match cached {
                Some(profile) => profile,
                None => {
                    let headers = if signed_in {
                        self.headers(false).await.unwrap_or_default()
                    } else {
                        self.cookie_headers()
                    };
                    let profile = if headers.is_empty() {
                        AccountProfile::default()
                    } else {
                        remote.account_profile(headers).await.unwrap_or_default()
                    };
                    *self.profile.lock().await = Some((Instant::now(), profile.clone()));
                    profile
                }
            };
            let mut improved = false;
            if !resolved.name.is_empty() && (name.is_empty() || name == "Аккаунт Google") {
                name = resolved.name;
                improved = true;
            }
            if handle.is_empty() && !resolved.handle.is_empty() {
                handle = resolved.handle;
                improved = true;
            }
            if email.is_empty() && !resolved.email.is_empty() {
                email = resolved.email;
                improved = true;
            }
            if signed_in && improved {
                let _ = self
                    .host
                    .set(
                        auth,
                        json!({"refresh": refresh, "name": name, "handle": handle, "email": email}),
                        true,
                    )
                    .await;
            }
        }
        let flow = self.flow.lock().unwrap();
        Ok(json!({
            "signed_in": signed_in,
            "name": name,
            "handle": handle,
            "email": email,
            "code": flow.code,
            "url": flow.url,
            "error": flow.error
        }))
    }

    pub async fn begin(self: &Arc<Self>, remote: &Arc<Remote>) -> Result<Value, String> {
        let mut token = self.token.lock().await;
        let device = hex::encode(random::<16>()?);
        let reply = self
            .form(
                "device/code",
                &[
                    (
                        "scope",
                        "http://gdata.youtube.com https://www.googleapis.com/auth/youtube",
                    ),
                    ("device_id", &device),
                    ("device_model", "ytlr::"),
                ],
            )
            .await?;
        let code = text(&reply["user_code"]);
        let device_code = text(&reply["device_code"]);
        if code.is_empty() || device_code.is_empty() {
            return Err(format!("Google не выдал код {}", text(&reply["error"])));
        }
        let interval = reply["interval"].as_u64().unwrap_or(5).clamp(5, 60);
        let ttl = reply["expires_in"].as_u64().unwrap_or(1800).clamp(5, 1800);
        *token = None;
        {
            let mut flow = self.flow.lock().unwrap();
            if let Some(task) = flow.task.take() {
                task.abort();
            }
            flow.code = code;
            flow.url = ["verification_url", "verification_uri"]
                .into_iter()
                .map(|key| text(&reply[key]))
                .find(|url| {
                    reqwest::Url::parse(url).ok().is_some_and(|u| {
                        u.scheme() == "https"
                            && matches!(
                                u.host_str(),
                                Some(
                                    "google.com"
                                        | "www.google.com"
                                        | "youtube.com"
                                        | "www.youtube.com"
                                )
                            )
                    })
                })
                .unwrap_or_else(|| "https://www.google.com/device".into());
            flow.error.clear();
            let account = self.clone();
            let remote_bg = Arc::clone(remote);
            flow.task = Some(tokio::spawn(async move {
                let result = tokio::time::timeout(
                    Duration::from_secs(ttl),
                    account.poll(&remote_bg, &device_code, interval),
                )
                .await
                .unwrap_or_else(|_| Err("Код истёк".into()));
                let mut flow = account.flow.lock().unwrap();
                flow.code.clear();
                flow.url.clear();
                flow.error = result.err().unwrap_or_default();
                flow.task.take();
            }));
        }
        drop(token);
        self.state(remote).await
    }

    async fn poll(&self, remote: &Remote, code: &str, mut interval: u64) -> Result<(), String> {
        loop {
            tokio::time::sleep(Duration::from_secs(interval)).await;
            let Ok(reply) = self
                .form(
                    "token",
                    &[
                        ("client_secret", KEY),
                        ("code", code),
                        ("grant_type", "http://oauth.net/grant_type/device/1.0"),
                    ],
                )
                .await
            else {
                continue;
            };
            match reply["error"].as_str().unwrap_or_default() {
                "" => {}
                "authorization_pending" => continue,
                "slow_down" => {
                    interval += 5;
                    continue;
                }
                error => return Err(format!("Вход в YouTube: {error}")),
            }
            let refresh = text(&reply["refresh_token"]);
            let access = text(&reply["access_token"]);
            if refresh.is_empty() || access.is_empty() {
                return Err("Google не выдал токен YouTube".into());
            }
            let profile = if let Ok(mut value) = HeaderValue::from_str(&format!("Bearer {access}")) {
                value.set_sensitive(true);
                let mut headers = HeaderMap::new();
                headers.insert(AUTHORIZATION, value);
                remote.account_profile(headers).await.unwrap_or_default()
            } else {
                AccountProfile::default()
            };
            let name = if profile.name.is_empty() {
                "Аккаунт Google".to_string()
            } else {
                profile.name.clone()
            };
            let mut token = self.token.lock().await;
            let before = self.host.config().await?["auth"].clone();
            self.host
                .set(
                    before,
                    json!({
                        "refresh": refresh,
                        "name": name,
                        "handle": profile.handle,
                        "email": profile.email
                    }),
                    true,
                )
                .await?;
            *token = Some((expiry(&reply), refresh, access));
            *self.profile.lock().await = Some((Instant::now(), profile));
            return Ok(());
        }
    }

    pub async fn logout(&self) -> Result<(), String> {
        let mut token = self.token.lock().await;
        self.close();
        *token = None;
        *self.profile.lock().await = None;
        let before = self.host.config().await?["auth"].clone();
        self.host
            .set(before, json!({"refresh":"","name":"","handle":"","email":""}), false)
            .await
    }

    pub fn close(&self) {
        let old = std::mem::take(&mut *self.flow.lock().unwrap());
        if let Some(task) = old.task {
            task.abort();
        }
    }

    async fn form(&self, path: &str, values: &[(&str, &str)]) -> Result<Value, String> {
        let mut fields = values.to_vec();
        fields.push(("client_id", CLIENT));
        let response = self
            .host
            .client()
            .await?
            .post(format!("https://www.youtube.com/o/oauth2/{path}"))
            .header("User-Agent", TV_AGENT)
            .timeout(Duration::from_secs(10))
            .form(&fields)
            .send()
            .await
            .map_err(|_| "Нет соединения с Google")?;
        let status = response.status();
        // OAuth errors return HTTP 400 with a machine-readable reason.
        let mut data = Vec::new();
        let mut response = response;
        while let Some(chunk) = response.chunk().await.map_err(|_| "Обрыв ответа Google")?
        {
            if data.len() + chunk.len() > 1 << 20 {
                return Err("Слишком большой ответ Google".into());
            }
            data.extend_from_slice(&chunk);
        }
        serde_json::from_slice(&data).map_err(|_| format!("Google ответил {status}"))
    }

    pub async fn headers(&self, cookies_first: bool) -> Result<HeaderMap, String> {
        let cookies = self.cookie_headers();
        if cookies_first && !cookies.is_empty() {
            return Ok(cookies);
        }
        let mut token = self.token.lock().await;
        let auth = self.host.config().await?["auth"].clone();
        let refresh = text(&auth["refresh"]);
        if refresh.is_empty() {
            return Ok(cookies);
        }
        let access = if let Some((exp, _, access)) = token
            .as_ref()
            .filter(|(exp, key, _)| *exp > Instant::now() && key == &refresh)
        {
            let _ = exp;
            access.clone()
        } else {
            let reply = self
                .form(
                    "token",
                    &[
                        ("client_secret", KEY),
                        ("refresh_token", &refresh),
                        ("grant_type", "refresh_token"),
                    ],
                )
                .await?;
            let access = text(&reply["access_token"]);
            if access.is_empty() {
                if reply["error"] == "invalid_grant" {
                    self.host
                        .set(auth, json!({"refresh":"","name":"","handle":"","email":""}), false)
                        .await?;
                    *token = None;
                    *self.profile.lock().await = None;
                    return Ok(cookies);
                }
                return Err("Google не обновил токен YouTube".into());
            }
            *token = Some((expiry(&reply), refresh, access.clone()));
            access
        };
        let mut headers = HeaderMap::new();
        let mut value = HeaderValue::from_str(&format!("Bearer {access}"))
            .map_err(|_| "Неверный токен YouTube")?;
        value.set_sensitive(true);
        headers.insert(AUTHORIZATION, value);
        Ok(headers)
    }

    pub fn has_cookies(&self) -> bool {
        self.host.data.join(COOKIES).is_file()
    }

    pub async fn is_signed_in(&self) -> bool {
        if self.has_cookies() {
            return true;
        }
        let Ok(config) = self.host.config().await else {
            return false;
        };
        !text(&config["auth"]["refresh"]).is_empty()
    }

    pub fn web_headers(&self) -> HeaderMap {
        self.cookie_headers()
    }

    fn cookie_headers(&self) -> HeaderMap {
        fs::read_to_string(self.host.data.join(COOKIES))
            .ok()
            .and_then(|data| parse_cookies(&data).ok())
            .unwrap_or_default()
    }

    pub async fn set_cookies(&self, remote: &Remote, data: &str) -> Result<(), String> {
        if data.len() > 200 << 10 {
            return Err("Файл cookies.txt слишком большой".into());
        }
        remote.check_cookies(parse_cookies(data)?).await?;
        save(&self.host.data.join(COOKIES), data.as_bytes())
    }

    pub fn clear_cookies(&self) -> Result<(), String> {
        match fs::remove_file(self.host.data.join(COOKIES)) {
            Ok(()) => Ok(()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(e) => Err(e.to_string()),
        }
    }
}

fn expiry(reply: &Value) -> Instant {
    Instant::now()
        + Duration::from_secs(
            reply["expires_in"]
                .as_u64()
                .unwrap_or(3600)
                .clamp(61, 86400)
                - 60,
        )
}

fn parse_cookies(data: &str) -> Result<HeaderMap, String> {
    let mut cookies = std::collections::BTreeMap::new();
    let timestamp = now() / 1000;
    for line in data.lines() {
        let line = line.strip_prefix("#HttpOnly_").unwrap_or(line);
        if line.starts_with('#') {
            continue;
        }
        let parts: Vec<_> = line.split('\t').collect();
        let [domain, _, path, _, expiration, name, value] = parts.as_slice() else {
            continue;
        };
        let domain = domain.trim_start_matches('.');
        if !matches!(domain, "youtube.com" | "www.youtube.com" | "music.youtube.com")
            || !"/youtubei/v1/player".starts_with(path)
        {
            continue;
        }
        if !expiration
            .parse::<i64>()
            .is_ok_and(|v| v == 0 || v > timestamp)
        {
            continue;
        }
        if name.is_empty()
            || !name
                .bytes()
                .all(|c| c.is_ascii_alphanumeric() || c == b'_' || c == b'-')
            || value.is_empty()
            || !value
                .bytes()
                .all(|b| matches!(b, 0x21 | 0x23..=0x2b | 0x2d..=0x3a | 0x3c..=0x5b | 0x5d..=0x7e))
        {
            continue;
        }
        cookies.insert(*name, *value);
    }
    let sid = cookies
        .get("SAPISID")
        .or_else(|| cookies.get("__Secure-3PAPISID"))
        .filter(|_| {
            cookies.contains_key("SID")
                || cookies.contains_key("__Secure-1PSID")
                || cookies.contains_key("__Secure-3PSID")
        })
        .ok_or("В cookies.txt нет действующего входа в YouTube")?;
    let origin = "https://www.youtube.com";
    let header = cookies
        .iter()
        .map(|(k, v)| format!("{k}={v}"))
        .collect::<Vec<_>>()
        .join("; ");
    let auth = sapisid_auth_from_cookie_header(&header, origin)
        .ok_or("В cookies.txt нет действующего входа в YouTube")?;
    let mut out = HeaderMap::new();
    for (name, value) in [(AUTHORIZATION, auth), (COOKIE, header)] {
        let mut value = HeaderValue::from_str(&value).map_err(|_| "Неверный формат кук YouTube")?;
        value.set_sensitive(true);
        out.insert(name, value);
    }
    out.insert("X-Origin", HeaderValue::from_static(origin));
    out.insert("Origin", HeaderValue::from_static(origin));
    out.insert("X-Goog-AuthUser", HeaderValue::from_static("0"));
    out.insert("X-YouTube-Client-Name", HeaderValue::from_static("1"));
    out.insert(
        "X-YouTube-Client-Version",
        HeaderValue::from_static(WEB_VERSION),
    );
    Ok(out)
}

pub(crate) fn sapisid_auth_from_cookie_header(cookie_header: &str, origin: &str) -> Option<String> {
    let mut cookies = std::collections::BTreeMap::new();
    for part in cookie_header.split(';') {
        let Some((name, value)) = part.trim().split_once('=') else {
            continue;
        };
        let name = name.trim();
        let value = value.trim();
        if !name.is_empty() && !value.is_empty() {
            cookies.insert(name, value);
        }
    }
    let sid = cookies
        .get("SAPISID")
        .or_else(|| cookies.get("__Secure-3PAPISID"))
        .copied()?;
    let timestamp = now() / 1000;
    let hash = |value: &str| {
        let input = format!("{timestamp} {value} {origin}");
        let digest =
            ring::digest::digest(&ring::digest::SHA1_FOR_LEGACY_USE_ONLY, input.as_bytes());
        format!("{timestamp}_{}", hex::encode(digest.as_ref()))
    };
    let mut auth = format!("SAPISIDHASH {}", hash(sid));
    for (name, prefix) in [
        ("__Secure-1PAPISID", "SAPISID1PHASH"),
        ("__Secure-3PAPISID", "SAPISID3PHASH"),
    ] {
        if let Some(value) = cookies.get(name) {
            auth += &format!(" {prefix} {}", hash(value));
        }
    }
    Some(auth)
}

static COOKIE_FILE_LOCK: Mutex<()> = Mutex::new(());

const REFRESHABLE_COOKIES: &[&str] = &[
    "SIDCC",
    "__Secure-1PSIDCC",
    "__Secure-3PSIDCC",
    "__Secure-1PSIDTS",
    "__Secure-3PSIDTS",
    "__Secure-1PSIDRTS",
    "__Secure-3PSIDRTS",
    "SAPISID",
    "APISID",
    "HSID",
    "SSID",
    "SID",
    "__Secure-1PSID",
    "__Secure-3PSID",
    "__Secure-1PAPISID",
    "__Secure-3PAPISID",
    "LOGIN_INFO",
    "VISITOR_INFO1_LIVE",
    "YSC",
];

struct ParsedSetCookie {
    name: String,
    value: String,
    domain: String,
    path: String,
    secure: bool,
    expires: i64,
}

fn parse_set_cookie_line(raw: &str, now_sec: i64) -> Option<ParsedSetCookie> {
    let mut parts = raw.split(';');
    let first = parts.next()?.trim();
    let (name, value) = first.split_once('=')?;
    let name = name.trim();
    let value = value.trim();
    if !REFRESHABLE_COOKIES.contains(&name) {
        return None;
    }
    if value.is_empty()
        || value.eq_ignore_ascii_case("deleted")
        || value.eq_ignore_ascii_case("expired")
        || !value
            .bytes()
            .all(|b| matches!(b, 0x21 | 0x23..=0x2b | 0x2d..=0x3a | 0x3c..=0x5b | 0x5d..=0x7e))
    {
        return None;
    }

    let mut domain = ".youtube.com".to_string();
    let mut path = "/".to_string();
    let mut secure = name.starts_with("__Secure-");
    let mut max_age: Option<i64> = None;

    for attr in parts {
        let attr = attr.trim();
        if attr.eq_ignore_ascii_case("secure") {
            secure = true;
            continue;
        }
        let Some((k, v)) = attr.split_once('=') else {
            continue;
        };
        let k = k.trim();
        let v = v.trim();
        if k.eq_ignore_ascii_case("max-age") {
            if let Ok(secs) = v.parse::<i64>() {
                if secs <= 0 {
                    return None;
                }
                max_age = Some(secs);
            }
        } else if k.eq_ignore_ascii_case("domain") {
            let clean = v.trim_start_matches('.').to_ascii_lowercase();
            if matches!(clean.as_str(), "youtube.com" | "music.youtube.com" | "www.youtube.com") {
                domain = ".youtube.com".to_string();
            }
        } else if k.eq_ignore_ascii_case("path") && v.starts_with('/') {
            path = v.to_string();
        }
    }

    let expires = now_sec + max_age.unwrap_or(86400 * 365);
    Some(ParsedSetCookie {
        name: name.to_string(),
        value: value.to_string(),
        domain,
        path,
        secure,
        expires,
    })
}

pub(crate) fn merge_set_cookies(data_dir: &std::path::Path, set_cookies: &[String]) -> usize {
    if set_cookies.is_empty() {
        return 0;
    }
    let path = data_dir.join(COOKIES);
    if !path.is_file() {
        return 0;
    }
    let _guard = COOKIE_FILE_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let Ok(existing) = fs::read_to_string(&path) else {
        return 0;
    };
    let now_sec = now() / 1000;
    let mut updates: std::collections::BTreeMap<String, ParsedSetCookie> =
        std::collections::BTreeMap::new();
    for raw in set_cookies {
        if let Some(parsed) = parse_set_cookie_line(raw, now_sec) {
            updates.insert(parsed.name.clone(), parsed);
        }
    }
    if updates.is_empty() {
        return 0;
    }

    let mut matched = std::collections::HashSet::new();
    let mut changed = 0usize;
    let mut lines: Vec<String> = Vec::new();
    for line in existing.lines() {
        let is_http_only = line.starts_with("#HttpOnly_");
        let stripped = line.strip_prefix("#HttpOnly_").unwrap_or(line);
        if stripped.starts_with('#') {
            lines.push(line.to_string());
            continue;
        }
        let cols: Vec<&str> = stripped.split('\t').collect();
        if let [domain, include_sub, cpath, secure_flag, exp, cname, cval] = cols.as_slice()
            && let Some(upd) = updates.get(*cname)
        {
            matched.insert(upd.name.clone());
            let new_exp = upd.expires.to_string();
            if *cval != upd.value || *exp != new_exp {
                changed += 1;
                let prefix = if is_http_only { "#HttpOnly_" } else { "" };
                lines.push(format!(
                    "{prefix}{domain}\t{include_sub}\t{cpath}\t{secure_flag}\t{new_exp}\t{cname}\t{}",
                    upd.value
                ));
            } else {
                lines.push(line.to_string());
            }
            continue;
        }
        lines.push(line.to_string());
    }

    for (name, upd) in &updates {
        if matched.contains(name) {
            continue;
        }
        changed += 1;
        let sec_str = if upd.secure { "TRUE" } else { "FALSE" };
        lines.push(format!(
            "{}\tTRUE\t{}\t{}\t{}\t{}\t{}",
            upd.domain, upd.path, sec_str, upd.expires, upd.name, upd.value
        ));
    }

    if changed == 0 {
        return 0;
    }

    let mut out = lines.join("\n");
    if existing.ends_with('\n') || !out.ends_with('\n') {
        out.push('\n');
    }
    if parse_cookies(&out).is_err() {
        return 0;
    }
    if save(&path, out.as_bytes()).is_err() {
        return 0;
    }
    changed
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sapisid_auth_from_cookie_header_computes_all_hashes() {
        let cookie = "SID=sid_val; SAPISID=sapi_val; __Secure-1PAPISID=p1_val; __Secure-3PAPISID=p3_val";
        let auth = sapisid_auth_from_cookie_header(cookie, "https://music.youtube.com")
            .expect("should produce SAPISIDHASH");
        assert!(auth.contains("SAPISIDHASH "));
        assert!(auth.contains("SAPISID1PHASH "));
        assert!(auth.contains("SAPISID3PHASH "));
    }

    #[test]
    fn parse_cookies_accepts_music_youtube_domain() {
        let data = [
            ".music.youtube.com\tTRUE\t/\tTRUE\t0\tSID\ttest_sid",
            ".music.youtube.com\tTRUE\t/\tTRUE\t0\tSAPISID\ttest_sapisid",
        ]
        .join("\n");
        let headers = parse_cookies(&data).expect("music.youtube.com cookies should parse");
        assert!(headers.contains_key(AUTHORIZATION));
        assert!(headers.contains_key(COOKIE));
    }

    #[test]
    fn merge_set_cookies_updates_sidcc_and_psidts_and_ignores_deletes() {
        let dir = std::env::temp_dir().join(format!("jarvis_yt_ck_{}", now()));
        fs::create_dir_all(&dir).unwrap();
        let initial = [
            "# Netscape HTTP Cookie File",
            ".youtube.com\tTRUE\t/\tTRUE\t0\tSID\ttest_sid",
            ".youtube.com\tTRUE\t/\tTRUE\t0\tSAPISID\ttest_sapisid",
            ".youtube.com\tTRUE\t/\tTRUE\t100\tSIDCC\told_sidcc",
        ]
        .join("\n")
            + "\n";
        fs::write(dir.join(COOKIES), &initial).unwrap();

        let incoming = vec![
            "SIDCC=new_sidcc_val; Max-Age=31536000; Path=/; Domain=.youtube.com; Secure".to_string(),
            "__Secure-1PSIDTS=fresh_ts_val; Max-Age=86400; Path=/; Domain=.youtube.com; Secure".to_string(),
            "SAPISID=deleted; Max-Age=0; Path=/; Domain=.youtube.com; Secure".to_string(),
            "SID=; Path=/; Domain=.youtube.com; Secure".to_string(),
            "UNRELATED=abc; Path=/; Domain=.youtube.com".to_string(),
        ];
        let updated = merge_set_cookies(&dir, &incoming);
        assert_eq!(updated, 2);

        let content = fs::read_to_string(dir.join(COOKIES)).unwrap();
        assert!(content.contains("\tSIDCC\tnew_sidcc_val"));
        assert!(content.contains("\t__Secure-1PSIDTS\tfresh_ts_val"));
        assert!(content.contains("\tSAPISID\ttest_sapisid"));
        assert!(content.contains("\tSID\ttest_sid"));
        assert!(!content.contains("UNRELATED"));

        let _ = fs::remove_dir_all(&dir);
    }
}
