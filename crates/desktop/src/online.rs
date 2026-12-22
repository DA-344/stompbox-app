//! Looks for sounds on myinstants.com, where people share them. It has no API, so this reads its pages. Only what
//! the user asks for is fetched, and nothing about them is sent.

use std::{io, time::Duration};

use serde::Serialize;

use crate::site;

const PLACE: &str = "https://www.myinstants.com";
const MAX_PAGE: u64 = 4 << 20;
const MAX_SOUND: u64 = 32 << 20;

#[derive(Debug, PartialEq, Serialize)]
pub struct Found {
    /// What [`get`] needs.
    pub file: String,
    pub name: String,
}

/// Page after page, from 1. What's popular where people speak `language`, if `text` is empty.
pub fn find(text: &str, page: u32, language: &str) -> io::Result<Vec<Found>> {
    let address = match text.trim() {
        "" => format!("{PLACE}/en/index/{}/?page={page}", country(language)),
        text => format!("{PLACE}/en/search/?name={}&page={page}", encoded(text)),
    };
    let html = fetch(&address, MAX_PAGE)?.unwrap_or_default();
    Ok(read(&String::from_utf8_lossy(&html)))
}

/// The file of one of them.
pub fn get(file: &str) -> io::Result<Vec<u8>> {
    if !safe(file) {
        return Err(io::Error::other("that isn't a sound"));
    }
    // Some come encoded already.
    let file = encoded(file).replace("%25", "%");
    fetch(&format!("{PLACE}/media/sounds/{file}"), MAX_SOUND)?.ok_or_else(|| io::Error::other("gone"))
}

/// None when there's no such page, which is also how it says that nothing was found.
fn fetch(address: &str, most: u64) -> io::Result<Option<Vec<u8>>> {
    let offline = |_| io::Error::other("offline");
    let mut answer = site::agent(Duration::from_secs(20)).get(address).call().map_err(offline)?;
    match answer.status().as_u16() {
        404 => Ok(None),
        200..300 => answer.body_mut().with_config().limit(most).read_to_vec().map(Some).map_err(offline),
        _ => Err(io::Error::other("offline")),
    }
}

fn country(language: &str) -> &'static str {
    match language {
        "es" | "ca" => "es",
        "fr" => "fr",
        "de" => "de",
        "it" => "it",
        "pt-BR" => "br",
        _ => "us",
    }
}

fn encoded(text: &str) -> String {
    let one = |b: u8| if b.is_ascii_alphanumeric() || b"-_.~".contains(&b) { char::from(b).to_string() } else { format!("%{b:02X}") };
    text.bytes().map(one).collect()
}

/// Whether it's only the name of a file, so nothing else can be asked for with it.
fn safe(file: &str) -> bool {
    let hidden = ["%2e", "%2f", "%5c", "%3f", "%23"].iter().any(|code| file.to_lowercase().contains(code));
    !file.is_empty() && file.len() < 300 && !file.starts_with('.') && !hidden && !file.contains(|c: char| c.is_control() || "/\\?#".contains(c))
}

fn read(html: &str) -> Vec<Found> {
    let one = |part: &str| {
        let file = plain(between(part, "play('/media/sounds/", "'")?);
        let name = plain(between(part, "instant-link", "</a>")?.split_once('>')?.1);
        let name = name.split_whitespace().collect::<Vec<_>>().join(" ");
        (safe(&file) && !name.is_empty()).then_some(Found { file, name })
    };
    html.split("<div class=\"instant\">").skip(1).filter_map(one).collect()
}

fn between<'a>(text: &'a str, start: &str, end: &str) -> Option<&'a str> {
    text.split_once(start)?.1.split_once(end).map(|(found, _)| found)
}

/// Undoes HTML's `&amp;` and the like.
fn plain(text: &str) -> String {
    let mut out = String::new();
    let mut rest = text;
    while let Some((before, after)) = rest.split_once('&') {
        out.push_str(before);
        let known = after.split_once(';').and_then(|(name, after)| {
            let number = |digits: &str, base| u32::from_str_radix(digits, base).ok().and_then(char::from_u32);
            let c = match name {
                "amp" => Some('&'),
                "lt" => Some('<'),
                "gt" => Some('>'),
                "quot" => Some('"'),
                "apos" => Some('\''),
                "nbsp" => Some(' '),
                _ => name.strip_prefix("#x").map_or_else(|| name.strip_prefix('#').and_then(|n| number(n, 10)), |n| number(n, 16)),
            };
            c.map(|c| (c, after))
        });
        match known {
            Some((c, after)) => {
                out.push(c);
                rest = after;
            }
            None => {
                out.push('&');
                rest = after;
            }
        }
    }
    out + rest
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sounds_are_found_in_a_page() {
        let one = |file: &str, name: &str| {
            format!(
                r#"<div class="instant"><div class="circle" style="background-color:#ffff33;"></div>
                <button class="small-button" onclick="play('/media/sounds/{file}', 'loader-1', 'x')" title="Play" type="button"></button>
                <a href="/en/instant/x/" class="instant-link link-secondary">{name}</a></div>"#
            )
        };
        let html = ["<html>".into(), one("a_b-1.mp3", "Tom &amp; Jerry&#x27;s\n  <3 &so"), one("../secret", "no"), one("ñ 2.mp3", "¡Señora!")].concat();
        let found = |file: &str, name: &str| Found { file: file.into(), name: name.into() };
        assert_eq!(read(&html), [found("a_b-1.mp3", "Tom & Jerry's <3 &so"), found("ñ 2.mp3", "¡Señora!")]);
        assert_eq!(read("<html>something else"), []);
    }

    #[test]
    fn only_names_of_files_are_asked_for() {
        for fine in ["a.mp3", "a b.mp3", "a%20b.mp3", "ñ.mp3"] {
            assert!(safe(fine), "{fine}");
        }
        for bad in ["", "..", "../a", "a/b", "a\\b", "a?b", "a#b", "a%2fb", "%2E%2e", "a%20%2F"] {
            assert!(!safe(bad), "{bad}");
        }
        assert_eq!(encoded("señor &"), "se%C3%B1or%20%26");
    }
}
