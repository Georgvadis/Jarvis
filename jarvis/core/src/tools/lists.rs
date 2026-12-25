//! Local persistent shopping/todo/note lists stored on the speaker.

pub(crate) fn normalize_list_key(raw: &str) -> String {
    let low = raw.trim().to_lowercase().replace('ё', "е");
    if low.is_empty()
        || low.contains("покуп")
        || low.contains("продукт")
        || low.contains("магазин")
        || low == "shopping"
    {
        "shopping".into()
    } else if low.contains("дел") || low.contains("задач") || low == "todo" || low == "tasks" {
        "todo".into()
    } else {
        low.chars().take(40).collect()
    }
}

pub(crate) fn list_display_name(key: &str) -> &str {
    match key {
        "shopping" => "список покупок",
        "todo" => "список дел",
        other => other,
    }
}

pub(crate) fn load_lists(data_dir: &std::path::Path) -> std::collections::BTreeMap<String, Vec<String>> {
    let path = data_dir.join("lists.json");
    std::fs::read(&path)
        .ok()
        .and_then(|bytes| serde_json::from_slice(&bytes).ok())
        .unwrap_or_default()
}

pub(crate) fn save_lists(data_dir: &std::path::Path, map: &std::collections::BTreeMap<String, Vec<String>>) {
    let path = data_dir.join("lists.json");
    if let Ok(bytes) = serde_json::to_vec_pretty(map) {
        let _ = jarvis_station::atomic(&path, &bytes);
    }
}

pub(crate) fn lists_brief_summary(data_dir: &std::path::Path) -> Option<String> {
    let map = load_lists(data_dir);
    let mut parts = Vec::new();
    for (k, v) in &map {
        if !v.is_empty() {
            parts.push(format!("{}: {}", list_display_name(k), v.len()));
        }
    }
    if parts.is_empty() {
        None
    } else {
        Some(parts.join(", "))
    }
}

pub(crate) fn handle_manage_list(data_dir: &std::path::Path, list_key: &str, action: &str, items: &[String]) -> String {
    let mut map = load_lists(data_dir);
    let label = list_display_name(list_key);
    match action {
        "add" => {
            if items.is_empty() {
                return format!("Скажи, что добавить в {label}.");
            }
            let entry = map.entry(list_key.to_string()).or_default();
            let mut added = Vec::new();
            for raw in items {
                let clean = raw.trim().chars().take(120).collect::<String>();
                if clean.is_empty() {
                    continue;
                }
                let low = clean.to_lowercase();
                if !entry.iter().any(|x| x.to_lowercase() == low) {
                    entry.push(clean.clone());
                    added.push(clean);
                }
            }
            save_lists(data_dir, &map);
            if added.is_empty() {
                format!("Это уже есть в списке ({label}).")
            } else {
                format!("Добавила в {label}: {}.", added.join(", "))
            }
        }
        "list" => {
            let cur = map.get(list_key).cloned().unwrap_or_default();
            if cur.is_empty() {
                format!("Список ({label}) сейчас пуст.")
            } else {
                format!("В списке ({label}): {}.", cur.join(", "))
            }
        }
        "done" | "remove" => {
            if items.is_empty() {
                return format!("Скажи, какой пункт убрать из списка ({label}).");
            }
            let Some(entry) = map.get_mut(list_key) else {
                return format!("Список ({label}) уже пуст.");
            };
            let mut removed = Vec::new();
            for q in items {
                let ql = q.trim().to_lowercase();
                if ql.is_empty() {
                    continue;
                }
                if matches!(ql.as_str(), "all" | "все" | "всё") {
                    removed.extend(entry.drain(..));
                    break;
                }
                if let Some(pos) = entry
                    .iter()
                    .position(|x| x.to_lowercase() == ql || x.to_lowercase().contains(&ql) || ql.contains(&x.to_lowercase()))
                {
                    removed.push(entry.remove(pos));
                }
            }
            if entry.is_empty() {
                map.remove(list_key);
            }
            save_lists(data_dir, &map);
            if removed.is_empty() {
                format!("Не нашла такой пункт в списке ({label}).")
            } else {
                format!("Вычеркнула из списка ({label}): {}.", removed.join(", "))
            }
        }
        "clear" => {
            map.remove(list_key);
            save_lists(data_dir, &map);
            format!("Очистила {label}.")
        }
        _ => "Неизвестное действие со списком.".into(),
    }
}

