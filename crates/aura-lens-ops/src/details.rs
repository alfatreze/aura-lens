//! Optional public game data. Local paths, save data and profile identifiers stay on the Mac.
use crate::atomic_fs::write_validated_atomic;
use aura_lens_core::sha256_hex;
use base64::{Engine, engine::general_purpose::STANDARD};
use reqwest::Client;
use serde_json::{Value, json};
use std::{fs, path::Path, time::Duration};

fn wiki_article(url: &reqwest::Url) -> bool {
    url.scheme() == "https"
        && url.host_str() == Some("en.wikipedia.org")
        && url.username().is_empty()
        && url.password().is_none()
        && url.port().is_none()
        && url.path().starts_with("/wiki/")
        && url.query().is_none()
}

fn allow_attribution(url: &reqwest::Url) -> bool {
    if url.scheme() != "https"
        || url.port().is_some()
        || !url.username().is_empty()
        || url.password().is_some()
        || url.query().is_some()
        || url.fragment().is_some()
        || url.as_str().len() > 1024
    {
        return false;
    }
    wiki_article(url)
        || match url.host_str() {
            Some("creativecommons.org") => url.path() == "/licenses/by-sa/4.0/",
            Some("www.nintendolife.com") => {
                url.path().starts_with("/games/3ds/") && url.path().ends_with("/screenshots")
            }
            Some("github.com") => url.path() == "/libretro-thumbnails/Nintendo_-_Nintendo_DS",
            _ => false,
        }
}

pub fn open_attribution(url: String) -> Result<(), String> {
    let url = reqwest::Url::parse(&url).map_err(|_| "Invalid reference link.")?;
    if !allow_attribution(&url) {
        return Err("Unsupported reference link.".into());
    }
    let status = std::process::Command::new("/usr/bin/open")
        .arg(url.as_str())
        .status()
        .map_err(|_| "Could not open this link in your browser.")?;
    if status.success() {
        Ok(())
    } else {
        Err("Could not open this link in your browser.".into())
    }
}

fn recent_miss(path: &Path) -> bool {
    fs::symlink_metadata(path).is_ok_and(|m| {
        m.is_file()
            && m.modified()
                .ok()
                .and_then(|t| t.elapsed().ok())
                .is_some_and(|age| age.as_secs() < 86400)
    })
}

async fn fetch(client: &Client, dir: &Path, url: &str, limit: usize) -> Option<Vec<u8>> {
    let path = dir.join(sha256_hex(url.as_bytes()));
    if let Ok(m) = fs::metadata(&path)
        && m.len() <= limit as u64
        && m.modified().ok()?.elapsed().ok()?.as_secs() < 30 * 86400
    {
        return fs::read(&path).ok();
    }
    let miss = path.with_extension("miss");
    if recent_miss(&miss) {
        return None;
    }
    let mut res = client.get(url).send().await.ok()?;
    if matches!(res.status().as_u16(), 404 | 410) {
        let _ = write_validated_atomic(&miss, b"missing", |bytes| bytes == b"missing");
        return None;
    }
    if !res.status().is_success() || res.content_length().unwrap_or_default() > limit as u64 {
        return None;
    }
    let mut data = vec![];
    while let Some(b) = res.chunk().await.ok()? {
        if data.len() + b.len() > limit {
            return None;
        }
        data.extend_from_slice(&b)
    }
    if data.is_empty() {
        return None;
    }
    let _ = write_validated_atomic(&path, &data, |s| s == data);
    Some(data)
}
fn client() -> Result<Client, String> {
    Client::builder()
        .user_agent("AuraLens/0.1 (Nintendo DS desktop library; game details)")
        .https_only(true)
        .timeout(Duration::from_secs(8))
        .redirect(reqwest::redirect::Policy::custom(|attempt| {
            if attempt.previous().len() <= 3
                && attempt.previous().iter().all(wiki_article)
                && wiki_article(attempt.url())
            {
                attempt.follow()
            } else {
                attempt.stop()
            }
        }))
        .build()
        .map_err(|e| e.to_string())
}
fn valid_id(id: &str) -> bool {
    id.len() == 16 && id.starts_with("00040000") && id.bytes().all(|c| c.is_ascii_hexdigit())
}
fn wiki_url(name: &str) -> String {
    let mut u = reqwest::Url::parse("https://en.wikipedia.org/wiki/").unwrap();
    u.path_segments_mut()
        .unwrap()
        .pop_if_empty()
        .push(&name.replace(' ', "_"));
    u.into()
}
fn life_slug(name: &str) -> String {
    let raw = name
        .to_ascii_lowercase()
        .replace(['.', ':', '\'', ',', '!', '™'], "")
        .replace('é', "e")
        .replace('&', "and");
    raw.split(|c: char| !c.is_ascii_alphanumeric())
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join("_")
}
fn original(src: &str) -> Option<String> {
    let (_, tail) = src.split_once(".wikimedia.org/wikipedia/en/")?;
    let tail = tail.split('?').next()?;
    let path = if let Some(rest) = tail.strip_prefix("thumb/") {
        rest.rsplit_once('/')?.0
    } else {
        tail
    };
    let lower = path.to_ascii_lowercase();
    if path.split('/').count() != 3
        || !(lower.ends_with(".jpg") || lower.ends_with(".png") || lower.ends_with(".jpeg"))
    {
        return None;
    }
    Some(format!("https://upload.wikimedia.org/wikipedia/en/{path}"))
}
pub async fn eshop_cover(cache: &Path, code: &str) -> Result<String, String> {
    if !code.starts_with("CTR-N-") && !code.starts_with("KTR-N-") {
        return Err("Use the retail cover.".into());
    }
    let db: Value = serde_json::from_str(include_str!("../../../ui/src/lib/catalog/3ds.json"))
        .map_err(|e| e.to_string())?;
    let name = db
        .get(code)
        .and_then(|v| v.as_str())
        .ok_or("Unknown game serial.")?;
    let dir = cache.join("previews-v1");
    let page = fetch(&client()?, &dir, &wiki_url(name), 4000000)
        .await
        .ok_or("No alternate artwork.")?;
    let html = String::from_utf8(page).map_err(|_| "Invalid response.")?;
    let info = html
        .split_once("class=\"infobox")
        .and_then(|(_, s)| s.split_once("</table>"))
        .map(|(s, _)| s)
        .ok_or("No title art.")?;
    if !info.contains("Nintendo 3DS") && !info.contains("Nintendo_3DS") {
        return Err("Unconfirmed platform.".into());
    }
    let url = info
        .split("<img ")
        .skip(1)
        .filter_map(|s| original(s.split_once("src=\"")?.1.split_once('"')?.0))
        .next()
        .ok_or("No game artwork.")?;
    picture(cache, &url).await
}
// Restrict fallback artwork to figures specifically describing gameplay.
// Exclude box art, staff photos, promotional artwork and later remasters.
fn wiki_screens(html: &str) -> Vec<String> {
    let mut list = vec![];
    for figure in html
        .split("<figure")
        .skip(1)
        .filter_map(|s| s.split_once("</figure>").map(|v| v.0))
    {
        let Some((_, src)) = figure.split_once("src=\"") else {
            continue;
        };
        let Some((src, _)) = src.split_once('"') else {
            continue;
        };
        let Some(path) = original(src) else { continue };
        let desc = figure
            .split_once("<figcaption")
            .map(|v| v.1)
            .unwrap_or("")
            .to_ascii_lowercase();
        let lower = path.to_ascii_lowercase();
        if [
            "remaster",
            "nintendo switch",
            "concept art",
            "illustration",
            "cover art",
            "promotional",
            "trade show",
        ]
        .iter()
        .any(|k| desc.contains(k))
        {
            continue;
        }
        if [
            "gameplay",
            "screenshot",
            "in-game",
            "the player",
            "a player",
            "the top screen",
            "bottom screen",
            "a battle",
            "racing on",
        ]
        .iter()
        .any(|k| lower.contains(k) || desc.contains(k))
        {
            list.push(path);
        }
        if list.len() >= 4 {
            break;
        }
    }
    list
}
fn screens(html: &str) -> Vec<String> {
    let mut urls = vec![];
    for src in html.split("https://images.nintendolife.com/").skip(1) {
        let s = src
            .split(['"', '\'', ' ', '<', '>', '?', '&'])
            .next()
            .unwrap_or("");
        if s.len() > 250
            || !s
                .bytes()
                .all(|c| c.is_ascii_alphanumeric() || b"/_-.".contains(&c))
            || !s.ends_with(".jpg")
            || !s.contains("screen")
        {
            continue;
        }
        let Some((id, _)) = s.split_once('/') else {
            continue;
        };
        if urls
            .iter()
            .any(|url: &String| url.contains(&format!("/{id}/")))
        {
            continue;
        }
        urls.push(format!("https://images.nintendolife.com/{s}"));
        if urls.len() >= 6 {
            break;
        }
    }
    urls
}
fn ds_name(dat: &str, code: &str) -> Option<String> {
    let needle = format!("serial \"{code}\"");
    let id = dat
        .find(&needle)
        .or_else(|| dat.find(&format!("serial \"NTR-{code}")))
        .or_else(|| dat.find(&format!("serial \"TWL-{code}")))?;
    let begin = dat[..id].rfind("game (")?;
    let name = dat[begin..id].split_once("name \"")?.1.split('"').next()?;
    Some(name.to_string())
}
fn page_task(
    client: &Client,
    path: &Path,
    url: &str,
    max: usize,
) -> tokio::task::JoinHandle<Option<Vec<u8>>> {
    let (http, dir, url) = (client.clone(), path.to_path_buf(), url.to_owned());
    tokio::spawn(async move { fetch(&http, &dir, &url, max).await })
}
pub async fn details(cache: &Path, sys: &str, code: &str, tid: &str) -> Result<Value, String> {
    let dir = cache.join("previews-v1");
    let http = client()?;
    let valid = code.len() == 4 && code.bytes().all(|c| c.is_ascii_alphanumeric());
    let mut snap = String::new();
    let name = if sys == "3ds" && valid_id(tid) {
        let db: Value = serde_json::from_str(include_str!("../../../ui/src/lib/catalog/3ds.json"))
            .map_err(|e| e.to_string())?;
        db.get(code)
            .and_then(|v| v.as_str())
            .ok_or("Unknown game serial.")?
            .to_owned()
    } else if sys == "ds" && valid {
        let url = "https://raw.githubusercontent.com/libretro/libretro-database/master/metadat/no-intro/Nintendo%20-%20Nintendo%20DS.dat";
        let name = match &code[..3] {
            "AMC" => "Mario Kart DS (USA)".into(),
            "A2D" => "New Super Mario Bros. (USA)".into(),
            "ADM" => "Animal Crossing - Wild World (USA)".into(),
            "ASM" => "Super Mario 64 DS (USA)".into(),
            "AZE" => "Legend of Zelda, The - Phantom Hourglass (USA)".into(),
            _ => {
                let b = fetch(&http, &dir, url, 10000000)
                    .await
                    .ok_or("No DS record.")?;
                ds_name(&String::from_utf8_lossy(&b), code).ok_or("No DS record.")?
            }
        };
        snap = name.clone();
        let base = name.split(" (").next().unwrap_or("");
        let title = base.replace(" - ", ": ");
        if title.contains(", The:") {
            format!("The {}", title.replace(", The:", ":"))
        } else {
            title
        }
    } else {
        return Err("Unsupported game identifier.".into());
    };
    let wiki = match name.as_str() {
        "Mario & Luigi: Paper Jam Bros." => "Mario & Luigi: Paper Jam",
        "Fire Emblem Fates: Limited Edition" => "Fire Emblem Fates",
        "Bust-A-Move Universe" => "Bust-a-Move Universe",
        "Donkey Kong Country Returns 3D" => "Donkey Kong Country Returns",
        "3D Classics: Kid Icarus" => "Kid Icarus",
        "Yo-Kai Watch" => "Yo-kai Watch (video game)",
        _ => name.as_str(),
    };
    let article = wiki_url(wiki);
    let wiki_data = page_task(&http, &dir, &article, 4000000);
    let slug = life_slug(&name);
    let link = format!("https://www.nintendolife.com/games/{sys}/{slug}/screenshots");
    let gallery = (sys == "3ds").then(|| page_task(&http, &dir, &link, 1200000));
    let eshop = async {
        if sys != "3ds" {
            return None;
        }
        let b = fetch(
            &http,
            &dir,
            &format!("https://api.ghseshop.cc/{tid}"),
            600000,
        )
        .await?;
        let data: Value = serde_json::from_slice(&b).ok()?;
        if !data["tid"].as_str()?.eq_ignore_ascii_case(tid)
            || data["product_code"].as_str()? != code
        {
            return None;
        }
        Some(
            json!({"description":data["description"],"date":data["release_date_on_eshop"],"features":data["features"],"languages":data["languages"],"region":data["region"],"genres":data["genres"],"count":data["media"]["screenshots"]["compiled"].as_array().map(|a|a.len().min(6)).unwrap_or(0)}),
        )
    };
    let store = eshop.await;
    let page = wiki_data.await.ok().flatten();
    let shots = match gallery {
        Some(handle) => handle.await.ok().flatten(),
        None => None,
    };
    let images = shots
        .map(|b| screens(&String::from_utf8_lossy(&b)))
        .unwrap_or_default();
    let html = page
        .and_then(|b| String::from_utf8(b).ok())
        .unwrap_or_default();
    let info = html
        .find("<table class=\"infobox")
        .or_else(|| html.find("class=\"infobox"))
        .and_then(|start| html[start..].split_once("</table>"))
        .map(|(table, _)| table)
        .unwrap_or("");
    let lead = if info.is_empty() {
        ""
    } else {
        html.split_once(info)
            .map(|(_, tail)| tail.split("<h2").next().unwrap_or(""))
            .unwrap_or("")
    };
    let lead = lead
        .split("<p")
        .skip(1)
        .filter_map(|s| s.split_once('>')?.1.split_once("</p>").map(|(a, _)| a))
        .filter(|s| s.len() > 75)
        .take(2)
        .collect::<Vec<_>>()
        .join(" ");
    Ok(
        json!({"name":name,"lead":lead,"info":info,"article":article,"wikiImages":wiki_screens(&html),"images":images,"link":link,"store":store,"snap":snap}),
    )
}

pub async fn picture(cache: &Path, url: &str) -> Result<String, String> {
    let parsed = reqwest::Url::parse(url).map_err(|_| "Invalid picture")?;
    let allowed = match parsed.host_str() {
        Some("upload.wikimedia.org") => {
            parsed.path().starts_with("/wikipedia/en/") && parsed.path().split('/').count() == 6
        }
        Some("images.nintendolife.com") => parsed.path().ends_with(".jpg"),
        Some("api.ghseshop.cc") => parsed
            .path()
            .trim_start_matches('/')
            .split_once("/screen/")
            .is_some_and(|(id, n)| valid_id(id) && matches!(n, "1" | "2" | "3" | "4" | "5" | "6")),
        Some("raw.githubusercontent.com") => {
            parsed
                .path()
                .starts_with("/libretro-thumbnails/Nintendo_-_Nintendo_DS/master/Named_")
                && parsed.path().ends_with(".png")
        }
        _ => false,
    };
    if !allowed
        || parsed.scheme() != "https"
        || parsed.port().is_some()
        || parsed.query().is_some()
        || !parsed.username().is_empty()
        || parsed.password().is_some()
        || url.len() > 600
    {
        return Err("Unsupported image.".into());
    }
    let data = fetch(&client()?, &cache.join("previews-v1"), url, 2400000)
        .await
        .ok_or("No preview.")?;
    let kind = if data.starts_with(b"\x89PNG\r\n\x1a\n") {
        "png"
    } else if data.starts_with(b"\xff\xd8\xff") {
        "jpeg"
    } else {
        return Err("Invalid picture.".into());
    };
    Ok(format!(
        "data:image/{kind};base64,{}",
        STANDARD.encode(data)
    ))
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn caches_missing_titles_and_limits_external_links() {
        let tmp = tempfile::tempdir().unwrap();
        let miss = tmp.path().join("page.miss");
        assert!(!recent_miss(&miss));
        fs::write(&miss, b"missing").unwrap();
        assert!(recent_miss(&miss));
        let url = reqwest::Url::parse(&wiki_url("A Game")).unwrap();
        assert!(wiki_article(&url) && allow_attribution(&url));
        for unsafe_url in [
            "https://en.wikipedia.org.evil.test/wiki/Test",
            "http://en.wikipedia.org/wiki/Test",
            "https://foo@en.wikipedia.org/wiki/Test",
            "https://en.wikipedia.org:8443/wiki/Test",
            "https://www.nintendolife.com/login",
        ] {
            let url = reqwest::Url::parse(unsafe_url).unwrap();
            assert!(!wiki_article(&url) && !allow_attribution(&url));
        }
    }

    #[test]
    fn restrict_game_figures_to_gameplay() {
        let page = r#"<figure><img src="//thumb.wikimedia.org/wikipedia/en/thumb/a/a0/Shot.png/250px-Shot.png"><figcaption>A player exploring</figcaption></figure><figure><img src="//upload.wikimedia.org/wikipedia/en/thumb/a/a0/E3.jpg/250px-E3.jpg"><figcaption>A promotional photograph</figcaption></figure>"#;
        assert_eq!(
            wiki_screens(page),
            ["https://upload.wikimedia.org/wikipedia/en/a/a0/Shot.png"]
        );
        assert!(ds_name(r#"game ( name "Skies (Europe)" serial "ABCE" )"#, "XXXX").is_none());
        assert_eq!(
            ds_name(r#"game ( name "Skies (Europe)" serial "ABCE" )"#, "ABCE").unwrap(),
            "Skies (Europe)"
        );
    }
}
