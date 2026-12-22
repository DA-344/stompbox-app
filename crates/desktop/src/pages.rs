//! Serves the plugins' pages to the window. Each runs in a frame of its own, with no way out except what `ui/plugins.js`
//! answers.

use std::{collections::BTreeMap, sync::Mutex};

use tauri::http::{Request, Response, header::CONTENT_TYPE};

use crate::plugins::Pages;

/// Nothing from the internet, and nothing from the app.
const ONLY_ITSELF: &str = "default-src 'none'; script-src http://plugin.localhost 'unsafe-inline'; \
    style-src http://plugin.localhost 'unsafe-inline'; font-src http://plugin.localhost; \
    img-src http://plugin.localhost data: blob:; media-src blob: data:; form-action 'none'; base-uri 'none'";

const BACKGROUND: &str = r#"<!doctype html><meta charset="utf-8"><script src="stompbox.js"></script><script type="module" src="pages/main.js"></script>"#;

#[derive(Default)]
pub struct Served(Mutex<BTreeMap<String, BTreeMap<String, String>>>);

impl Served {
    pub fn set(&self, pages: Vec<Pages>) {
        *self.0.lock().unwrap() = pages.into_iter().map(|p| (p.id, p.files)).collect();
    }

    /// `http://plugin.localhost/<plugin>/<file>`
    pub fn answer(&self, request: &Request<Vec<u8>>) -> Response<Vec<u8>> {
        let file = request.uri().path().trim_start_matches('/').split_once('/').and_then(|(id, path)| self.find(id, path));
        let (status, kind, body) = match file {
            Some((kind, body)) => (200, kind, body),
            None => (404, "text/plain", Vec::new()),
        };
        Response::builder()
            .status(status)
            .header(CONTENT_TYPE, format!("{kind}; charset=utf-8"))
            .header("Content-Security-Policy", ONLY_ITSELF)
            // Frames have no origin of their own, and scripts that import others need this.
            .header("Access-Control-Allow-Origin", "*")
            .header("Cache-Control", "no-store")
            .body(body)
            .expect("the headers are fine")
    }

    fn find(&self, id: &str, path: &str) -> Option<(&'static str, Vec<u8>)> {
        let all = self.0.lock().unwrap();
        let files = all.get(id)?;
        let kind = match path.rsplit_once('.')?.1 {
            "html" => "text/html",
            "js" => "text/javascript",
            "css" => "text/css",
            "woff2" => "font/woff2",
            _ => return None,
        };
        let body = match path {
            "background.html" => BACKGROUND.into(),
            "stompbox.js" => include_bytes!("../ui/stompbox.js").to_vec(),
            "stompbox.css" => include_bytes!("../ui/look.css").to_vec(),
            "rubik.woff2" => include_bytes!("../ui/rubik.woff2").to_vec(),
            _ => files.get(path)?.clone().into_bytes(),
        };
        Some((kind, body))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_installed_plugins_files_are_served() {
        let served = Served::default();
        served.set(vec![Pages { id: "a".into(), files: [("pages/x.html".to_owned(), "hi".to_owned())].into() }]);
        let get = |path: &str| {
            let response = served.answer(&Request::builder().uri(format!("http://plugin.localhost{path}")).body(Vec::new()).unwrap());
            (response.status().as_u16(), response.headers()[CONTENT_TYPE].to_str().unwrap().to_owned(), response.into_body())
        };
        assert_eq!(get("/a/pages/x.html"), (200, "text/html; charset=utf-8".into(), b"hi".to_vec()));
        assert_eq!(get("/a/stompbox.js").0, 200);
        for missing in ["/b/pages/x.html", "/b/stompbox.js", "/a/pages/y.html", "/a", "/", "/a/../b/x.html"] {
            assert_eq!(get(missing).0, 404, "{missing}");
        }
    }
}
