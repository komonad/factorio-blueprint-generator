//! The current package version identifies the CLI, the Wasm engine and both
//! web distributions. The changelog uses plain headings and single-line items.

use fbg_core::GENERATOR_VERSION;
use serde::Serialize;
use std::fmt::Write as _;

const NOTES: &str = include_str!("../../CHANGELOG.md");

#[derive(Debug, Serialize)]
pub(super) struct Release<'a> {
    version: &'a str,
    date: Option<&'a str>,
    sections: Vec<Section<'a>>,
}

#[derive(Debug, Serialize)]
struct Section<'a> {
    title: &'a str,
    items: Vec<&'a str>,
}

fn parse<'a>(notes: &'a str, version: &str) -> Result<Vec<Release<'a>>, String> {
    let mut log = Vec::<Release>::new();
    for (i, s) in notes.lines().enumerate() {
        let line = s.trim();
        if line.is_empty() || line.starts_with("# ") {
            continue;
        }
        let invalid = || format!("CHANGELOG.md:{} invalid heading or list item", i + 1);
        if let Some(value) = line.strip_prefix("## ") {
            let (number, date) = value
                .split_once(" · ")
                .map_or((value, None), |(n, d)| (n, Some(d)));
            if number.is_empty()
                || !number
                    .bytes()
                    .all(|c| c.is_ascii_alphanumeric() || b".-+".contains(&c))
                || date == Some("")
            {
                return Err(invalid());
            }
            if log.iter().any(|r| r.version == number) {
                return Err(format!("CHANGELOG.md:{} duplicate version {number}", i + 1));
            }
            log.push(Release {
                version: number,
                date,
                sections: Vec::new(),
            });
        } else if let Some(title) = line.strip_prefix("### ") {
            log.last_mut().ok_or_else(invalid)?.sections.push(Section {
                title,
                items: Vec::new(),
            });
        } else if let Some(text) = line.strip_prefix("- ") {
            log.last_mut()
                .and_then(|r| r.sections.last_mut())
                .ok_or_else(invalid)?
                .items
                .push(text);
        } else {
            return Err(invalid());
        }
    }
    if log.first().is_none_or(|r| r.version != version) {
        return Err(format!(
            "CHANGELOG.md must start with the Cargo.toml package version {version}"
        ));
    }
    for entry in &log {
        if entry.sections.is_empty()
            || entry
                .sections
                .iter()
                .any(|section| section.items.is_empty())
        {
            return Err(format!(
                "CHANGELOG.md has no entries for a section of {}",
                entry.version
            ));
        }
    }
    Ok(log)
}

fn escape(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

pub(super) fn history() -> Result<Vec<Release<'static>>, String> {
    parse(NOTES, GENERATOR_VERSION)
}

fn render(entries: &[Release<'_>]) -> String {
    let mut out = String::new();
    for (i, r) in entries.iter().enumerate() {
        let version = escape(r.version);
        write!(
            out,
            r#"<details{}><summary><strong>v{version}</strong>"#,
            if i == 0 { " open" } else { "" }
        )
        .unwrap();
        if i == 0 {
            out.push_str("<span>当前版本</span>")
        }
        if let Some(date) = r.date {
            write!(out, "<time>{}</time>", escape(date)).unwrap();
        }
        out.push_str("</summary>");
        for section in &r.sections {
            write!(out, "<h3>{}</h3><ul>", escape(section.title)).unwrap();
            for text in &section.items {
                write!(out, "<li>{}</li>", escape(text)).unwrap();
            }
            out.push_str("</ul>");
        }
        out.push_str("</details>");
    }
    out
}

pub(super) fn page(
    template: &str,
    log: &[Release<'_>],
    game: &str,
    download: Option<&str>,
) -> String {
    let link = if let Some(path) = download {
        format!(
            r#"<a href="./{}" download>下载此版本的离线网页</a>"#,
            escape(path)
        )
    } else {
        String::from("<span>当前使用离线版</span>")
    };
    template
        .replace("__FBG_VERSION__", GENERATOR_VERSION)
        .replace("__FBG_GAME__", &escape(game))
        .replace("<!-- FBG_DOWNLOAD -->", &link)
        .replace("<!-- FBG_RELEASE_LOG -->", &render(log))
}

// Preserve ordinary relative URLs in the offline import map. Only the
// network build makes versioned requests, including requests from workers.
pub(super) fn cache_keys(mut text: String, modules: &[String]) -> String {
    let tag = format!("?v={GENERATOR_VERSION}");
    for asset in modules
        .iter()
        .map(|key| format!("{key}.js"))
        .chain(super::ASSETS.iter().map(|s| s.to_string()))
        .chain(["fbg.wasm", "network.json", "examples.json"].map(String::from))
    {
        text = text.replace(&format!(r#""./{asset}""#), &format!(r#""./{asset}{tag}""#));
    }
    text.replace("./icons.svg#", &format!("./icons.svg{tag}#"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn embedded_history_matches_the_package() {
        let entries = history().unwrap();
        let template = include_str!("../../web/index.html");
        let network = page(template, &entries, "2.1", Some("file.html"));
        let offline = page(template, &entries, "2.1", None);
        for html in [&network, &offline] {
            assert!(html.contains(&format!("v{GENERATOR_VERSION}")));
            assert!(!html.contains("__FBG_"));
            assert_eq!(html.matches("<details open><summary>").count(), 1);
            assert!(html.contains(&render(&entries)));
        }
        assert!(network.contains(r#"href="./file.html" download"#));
        assert!(!offline.contains("下载此版本的离线网页"));
    }

    #[test]
    fn reject_missing_duplicate_and_empty_entries() {
        for text in [
            "",
            "## 0.1.0\n### X\n- y",
            "## 0.2.0",
            "## 0.2.0\n### X",
            "## 0.2.0\n- y",
            "## 0.2.0\n### X\n- y\n## 0.2.0\n### X\n- z",
        ] {
            assert!(parse(text, "0.2.0").is_err(), "{text}");
        }
    }

    #[test]
    fn release_notes_are_plain_text() {
        let notes = parse("## 1.0.0\n### <b>\n- &<x>", "1.0.0").unwrap();
        assert!(render(&notes).contains("<h3>&lt;b&gt;</h3><ul><li>&amp;&lt;x&gt;</li>"));
    }
}
