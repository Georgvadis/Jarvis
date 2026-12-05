//! Интернет для ядра. Напрямую — для GitHub (обновления, каталог); через VPN — по галочке подключения (vpn.rs).

use serde_json::Value;
use std::{sync::OnceLock, time::Duration};

pub fn user_agent() -> String {
    format!("jarvisd/{}", crate::version())
}

/// Прямой клиент (без VPN): GitHub, каталог плагинов, обновления.
pub fn direct() -> &'static reqwest::Client {
    static C: OnceLock<reqwest::Client> = OnceLock::new();
    C.get_or_init(|| {
        reqwest::Client::builder()
            .user_agent(user_agent())
            .connect_timeout(Duration::from_secs(10))
            .timeout(Duration::from_secs(60))
            .pool_max_idle_per_host(2)
            .build()
            .expect("http")
    })
}

/// Клиент через SOCKS5 туннеля VPN (socks — «127.0.0.1:port»).
pub fn via_socks(socks: &str, user: &str, pass: &str, timeout: Duration) -> Result<reqwest::Client, String> {
    let proxy = reqwest::Proxy::all(format!("socks5h://{socks}")).map_err(|e| e.to_string())?.basic_auth(user, pass);
    reqwest::Client::builder()
        .user_agent(user_agent())
        .proxy(proxy)
        .connect_timeout(Duration::from_secs(10))
        .timeout(timeout)
        .build()
        .map_err(|e| e.to_string())
}

pub async fn get_json(url: &str) -> Result<Value, String> {
    let resp = direct()
        .get(url)
        .header("Accept", "application/vnd.github+json")
        .timeout(Duration::from_secs(25))
        .send()
        .await
        .map_err(|e| short(&e))?;
    let code = resp.status().as_u16();
    if code != 200 {
        return Err(format!("GitHub ответил {code}"));
    }
    let b = resp.bytes().await.map_err(|e| short(&e))?;
    if b.len() > 4 << 20 {
        return Err("слишком большой ответ".into());
    }
    serde_json::from_slice(&b).map_err(|e| e.to_string())
}

pub async fn download(url: &str, max: usize) -> Result<Vec<u8>, String> {
    let mut resp = direct().get(url).timeout(Duration::from_secs(300)).send().await.map_err(|e| short(&e))?;
    let code = resp.status().as_u16();
    if code != 200 {
        return Err(format!("скачивание: ответ {code}"));
    }
    let mut out = Vec::new();
    while let Some(chunk) = resp.chunk().await.map_err(|e| short(&e))? {
        out.extend_from_slice(&chunk);
        if out.len() > max {
            return Err(format!("файл больше {} МБ", max >> 20));
        }
    }
    Ok(out)
}

/// Прямой клиент без следования редиректам (для запросов с Bearer-токеном вроде pc_agent_token).
pub fn direct_no_redirect() -> &'static reqwest::Client {
    static C: OnceLock<reqwest::Client> = OnceLock::new();
    C.get_or_init(|| {
        reqwest::Client::builder()
            .user_agent(user_agent())
            .redirect(reqwest::redirect::Policy::none())
            .connect_timeout(Duration::from_secs(10))
            .timeout(Duration::from_secs(60))
            .pool_max_idle_per_host(2)
            .build()
            .expect("http")
    })
}

pub fn is_blocked_public_ip(ip: std::net::IpAddr) -> bool {
    match ip {
        std::net::IpAddr::V4(v4) => {
            let [a, b, _, _] = v4.octets();
            let is_cgnat = a == 100 && (64..=127).contains(&b);
            v4.is_loopback()
                || v4.is_private()
                || v4.is_link_local()
                || v4.is_unspecified()
                || v4.is_multicast()
                || v4.is_broadcast()
                || is_cgnat
        }
        std::net::IpAddr::V6(v6) => {
            if let Some(v4) = v6.to_ipv4_mapped() {
                return is_blocked_public_ip(std::net::IpAddr::V4(v4));
            }
            let segs = v6.segments();
            let is_ula = (segs[0] & 0xfe00) == 0xfc00;
            let is_link_local = (segs[0] & 0xffc0) == 0xfe80;
            v6.is_loopback() || v6.is_unspecified() || v6.is_multicast() || is_ula || is_link_local
        }
    }
}

pub fn is_lan_or_loopback_ip(ip: std::net::IpAddr) -> bool {
    match ip {
        std::net::IpAddr::V4(v4) => {
            v4.is_loopback() || v4.is_private()
        }
        std::net::IpAddr::V6(v6) => {
            if let Some(v4) = v6.to_ipv4_mapped() {
                return is_lan_or_loopback_ip(std::net::IpAddr::V4(v4));
            }
            let segs = v6.segments();
            let is_ula = (segs[0] & 0xfe00) == 0xfc00;
            v6.is_loopback() || is_ula
        }
    }
}

pub fn validate_lan_url(raw: &str) -> Result<String, String> {
    let trimmed = raw.trim().trim_end_matches('/');
    if trimmed.is_empty() || trimmed.len() > 200 || trimmed.chars().any(|c| c.is_whitespace() || c.is_control()) {
        return Err("Некорректный локальный URL".into());
    }
    let url = reqwest::Url::parse(trimmed).map_err(|_| "Некорректный локальный URL".to_string())?;
    if !matches!(url.scheme(), "http" | "https") || !url.username().is_empty() || url.password().is_some() {
        return Err("Локальный URL должен быть http:// или https:// без логина/пароля".into());
    }
    let host = url.host_str().ok_or_else(|| "В локальном URL не указан хост".to_string())?;
    let host_unbracketed = host.trim_start_matches('[').trim_end_matches(']');
    if let Ok(ip) = host_unbracketed.parse::<std::net::IpAddr>() {
        if !is_lan_or_loopback_ip(ip) {
            return Err("Локальный URL должен указывать на адрес локальной сети или localhost".into());
        }
        return Ok(trimmed.to_string());
    }
    let low = host_unbracketed.to_ascii_lowercase();
    if low == "localhost" || low.ends_with(".local") || low.ends_with(".lan") {
        return Ok(trimmed.to_string());
    }
    Err("Локальный URL должен указывать на локальный IP, localhost, .local или .lan".into())
}

pub fn validate_public_url(raw: &str) -> Result<String, String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.len() > 2000 || trimmed.chars().any(|c| c.is_whitespace() || c.is_control()) {
        return Err("Некорректный URL".into());
    }
    let url = reqwest::Url::parse(trimmed).map_err(|_| "Некорректный URL".to_string())?;
    if !matches!(url.scheme(), "http" | "https") || !url.username().is_empty() || url.password().is_some() {
        return Err("URL должен начинаться с http:// или https:// без логина/пароля".into());
    }
    let host = url.host_str().ok_or_else(|| "В URL не указан хост".to_string())?;
    let host_unbracketed = host.trim_start_matches('[').trim_end_matches(']');
    if let Ok(ip) = host_unbracketed.parse::<std::net::IpAddr>() {
        if is_blocked_public_ip(ip) {
            return Err("Запрещён доступ к локальным или служебным IP-адресам".into());
        }
        return Ok(trimmed.to_string());
    }
    let low = host_unbracketed.to_ascii_lowercase();
    if low == "localhost" || low.ends_with(".local") || low.ends_with(".localhost") || low.ends_with(".internal") {
        return Err("Запрещён доступ к локальным доменам".into());
    }
    Ok(trimmed.to_string())
}

pub async fn validate_public_url_dns(raw: &str) -> Result<String, String> {
    let valid = validate_public_url(raw)?;
    let url = reqwest::Url::parse(&valid).map_err(|_| "Некорректный URL".to_string())?;
    let host = url.host_str().ok_or_else(|| "В URL не указан хост".to_string())?;
    let host_unbracketed = host.trim_start_matches('[').trim_end_matches(']');
    if host_unbracketed.parse::<std::net::IpAddr>().is_ok() {
        return Ok(valid);
    }
    let port = url.port_or_known_default().unwrap_or(80);
    let addrs = tokio::time::timeout(
        Duration::from_secs(3),
        tokio::net::lookup_host((host_unbracketed, port)),
    )
    .await
    .map_err(|_| "Таймаут DNS-проверки URL".to_string())?
    .map_err(|_| "Не удалось разрешить домен URL".to_string())?;
    for addr in addrs {
        if is_blocked_public_ip(addr.ip()) {
            return Err("Домен указывает на локальный или служебный IP-адрес".into());
        }
    }
    Ok(valid)
}

/// Короткая причина ошибки сети — для панели и журнала.
pub fn short(e: &reqwest::Error) -> String {
    if e.is_timeout() {
        return "нет ответа (таймаут)".into();
    }
    if e.is_connect() {
        return "нет соединения".into();
    }
    let mut s = e.to_string();
    let mut src = std::error::Error::source(e);
    while let Some(x) = src {
        s = x.to_string();
        src = x.source();
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validates_lan_and_public_urls_against_ssrf() {
        assert!(validate_lan_url("http://192.168.1.50:8770/").is_ok());
        assert!(validate_lan_url("http://localhost:8768").is_ok());
        assert!(validate_lan_url("http://my-pc.local:8770").is_ok());
        assert!(validate_lan_url("http://169.254.169.254/latest/meta-data").is_err());
        assert!(validate_lan_url("https://evil.example.com").is_err());
        assert!(validate_lan_url("http://user:pass@192.168.1.50:8770").is_err());

        assert!(validate_public_url("https://www.youtube.com/watch?v=dQw4w9WgXcQ").is_ok());
        assert!(validate_public_url("http://127.0.0.1:8080/api").is_err());
        assert!(validate_public_url("http://[::1]:8080").is_err());
        assert!(validate_public_url("http://[::ffff:127.0.0.1]:8080").is_err());
        assert!(validate_public_url("http://169.254.169.254/latest").is_err());
        assert!(validate_public_url("http://192.168.1.10/admin").is_err());
        assert!(validate_public_url("http://printer.local/").is_err());
        assert!(validate_public_url("https://user@example.com/").is_err());
    }
}
