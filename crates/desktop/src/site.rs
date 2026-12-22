//! Talks to the website, and logs in through the browser. The other side is `lib/connect.ts` and `app/api/app` in its repo.

use std::{
    io::{self, BufRead, BufReader, Read, Write},
    net::{TcpListener, TcpStream},
    thread,
    time::{Duration, Instant},
};

use base64::{Engine, prelude::BASE64_URL_SAFE_NO_PAD};
use serde::Deserialize;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use ureq::{
    Agent, Body,
    http::{Method, Response},
    tls::{RootCerts, TlsConfig, TlsProvider},
};

use crate::{plugins::Listed, sounds::Sound};

const LOGIN_TIME: Duration = Duration::from_secs(300);
const MAX_DOWNLOAD: u64 = 32 << 20;
const MAX_APP: u64 = 300 << 20;

/// Where the website is. While developing, STOMPBOX_SITE can be http://localhost:3000, when it runs or when it's built.
pub fn address() -> String {
    let built = || option_env!("STOMPBOX_SITE").map(str::to_owned);
    let other = if cfg!(debug_assertions) { std::env::var("STOMPBOX_SITE").ok().or_else(built) } else { None };
    other.unwrap_or_else(|| "https://stompbox.dev-anony.dev".into())
}

#[derive(Debug)]
pub enum Problem {
    /// No connection, or the site isn't working.
    Offline,
    /// The key doesn't work any more.
    LoggedOut,
    /// The site says no, and why.
    Refused(String),
}

type Result<T> = std::result::Result<T, Problem>;

#[derive(Deserialize)]
pub struct Everything {
    pub user: User,
    pub plugins: Vec<Listed>,
}

#[derive(Deserialize)]
pub struct User {
    pub name: String,
}

pub struct Site {
    agent: Agent,
    pub key: String,
    /// What the site's messages should be in, like "es".
    pub language: String,
}

pub fn agent(longest: Duration) -> Agent {
    let tls = TlsConfig::builder().provider(TlsProvider::NativeTls).root_certs(RootCerts::PlatformVerifier).build();
    let config = Agent::config_builder()
        .tls_config(tls)
        .timeout_global(Some(longest))
        .http_status_as_error(false)
        .https_only(address().starts_with("https:"))
        .build();
    config.into()
}

/// A version of the app.
#[derive(Deserialize)]
pub struct Release {
    pub version: String,
    pub setup: Option<File>,
    pub portable: Option<File>,
}

#[derive(Deserialize)]
pub struct File {
    pub sha256: String,
    pub size: u64,
}

/// The newest version of the app, if there is any. Works without logging in.
pub fn newest() -> Result<Option<Release>> {
    Site::new(String::new()).send(Method::GET, "/version", None)?.body_mut().read_json().map_err(|_| Problem::Offline)
}

/// `kind` is "setup" or "portable". `progress` gets how much is here, from 0 to 100, and says whether to go on.
pub fn download_app(version: &str, kind: &str, size: u64, mut progress: impl FnMut(u8) -> bool) -> io::Result<Vec<u8>> {
    let page = format!("{}/download/{version}/{kind}", address());
    let mut answer = agent(Duration::from_secs(900)).get(page).call().map_err(io::Error::other)?;
    if !answer.status().is_success() {
        return Err(io::Error::other(format!("the website answered {}", answer.status())));
    }
    if size > MAX_APP {
        return Err(io::Error::other("it's too big"));
    }
    let mut bytes = Vec::with_capacity(size as usize);
    // One more than it should have, so one that's too long doesn't look fine.
    let mut body = answer.body_mut().as_reader().take(size + 1);
    let mut chunk = vec![0; 64 << 10];
    loop {
        let read = body.read(&mut chunk)?;
        bytes.extend_from_slice(&chunk[..read]);
        if !progress((bytes.len() as u64 * 100 / size.max(1)).min(100) as u8) {
            return Err(io::Error::other("cancelled"));
        }
        if read == 0 {
            return Ok(bytes);
        }
    }
}

impl Site {
    pub fn new(key: String) -> Self {
        Self { agent: agent(Duration::from_secs(20)), key, language: "en".into() }
    }

    fn send(&self, method: Method, path: &str, body: Option<Value>) -> Result<Response<Body>> {
        let request = ureq::http::Request::builder()
            .method(method)
            .uri(format!("{}/api/app{path}", address()))
            .header("Authorization", format!("Bearer {}", self.key))
            .header("Accept-Language", &self.language)
            .header("Content-Type", "application/json")
            .body(body.map(|b| b.to_string()).unwrap_or_default())
            .map_err(|_| Problem::Offline)?;
        // Deleting with a body is unusual, but it's empty.
        let request = self.agent.configure_request(request).allow_non_standard_methods(true).build();
        let mut response = self.agent.run(request).map_err(|e| {
            eprintln!("{path}: {e}");
            Problem::Offline
        })?;
        match response.status().as_u16() {
            200..300 => Ok(response),
            401 => Err(Problem::LoggedOut),
            400..500 => {
                let answer: Value = response.body_mut().read_json().unwrap_or_default();
                Err(answer["error"].as_str().map_or(Problem::Offline, |why| Problem::Refused(why.into())))
            }
            _ => Err(Problem::Offline),
        }
    }

    pub fn everything(&self) -> Result<Everything> {
        self.send(Method::GET, "", None)?.body_mut().read_json().map_err(|_| Problem::Offline)
    }

    pub fn save(&self, changes: Value) -> Result<()> {
        self.send(Method::PUT, "", Some(changes)).map(drop)
    }

    pub fn install(&self, id: &str) -> Result<()> {
        self.send(Method::PUT, &format!("/plugins/{id}"), None).map(drop)
    }

    /// Also removes the plugins that need it.
    pub fn remove(&self, id: &str) -> Result<()> {
        self.send(Method::DELETE, &format!("/plugins/{id}?all=1"), None).map(drop)
    }

    /// Something bigger, like a plugin's code at "/plugins/robot".
    pub fn download(&self, path: &str) -> Result<Vec<u8>> {
        let mut answer = self.send(Method::GET, path, None)?;
        answer.body_mut().with_config().limit(MAX_DOWNLOAD).read_to_vec().map_err(|_| Problem::Offline)
    }

    /// The sounds uploaded there.
    pub fn sounds(&self) -> Result<Vec<Sound>> {
        self.send(Method::GET, "/sounds", None)?.body_mut().read_json().map_err(|_| Problem::Offline)
    }

    pub fn log_out(&self) -> Result<()> {
        self.send(Method::DELETE, "", None).map(drop)
    }
}

fn secret() -> String {
    let mut bytes = [0; 32];
    getrandom::fill(&mut bytes).expect("Windows always has random numbers");
    BASE64_URL_SAFE_NO_PAD.encode(bytes)
}

/// Opens the website in the browser, which sends a code back to a port that only this PC can reach. Returns the key, or
/// None if `cancelled` says so or it takes too long.
pub fn log_in(mut cancelled: impl FnMut() -> bool) -> Result<Option<String>> {
    let (state, verifier) = (secret(), secret());
    let challenge = BASE64_URL_SAFE_NO_PAD.encode(Sha256::digest(&verifier));
    let listener = TcpListener::bind(("127.0.0.1", 0)).map_err(|e| Problem::Refused(e.to_string()))?;
    listener.set_nonblocking(true).map_err(|e| Problem::Refused(e.to_string()))?;
    let port = listener.local_addr().map_err(|e| Problem::Refused(e.to_string()))?.port();
    let page = format!("{}/connect?port={port}&state={state}&challenge={challenge}", address());
    if cfg!(debug_assertions) {
        eprintln!("Log in at {page}");
    }
    open::that_detached(page)
        .map_err(|e| Problem::Refused(e.to_string()))?;

    let start = Instant::now();
    while start.elapsed() < LOGIN_TIME && !cancelled() {
        let Ok((mut browser, _)) = listener.accept() else {
            thread::sleep(Duration::from_millis(50));
            continue;
        };
        // Browsers also ask for icons and such, and other programs can knock.
        let Some(code) = first_line(&browser).and_then(|line| code_in(&line, &state)) else {
            answer(&mut browser, "404 Not Found", "");
            continue;
        };
        let traded = Site::new(String::new()).send(Method::POST, "/token", Some(json!({ "code": code, "verifier": verifier })));
        let page = if traded.is_ok() { "/connect/done" } else { "/connect" };
        answer(&mut browser, "303 See Other", &format!("Location: {}{page}\r\n", address()));
        let reply: Value = traded?.body_mut().read_json().map_err(|_| Problem::Offline)?;
        return reply["key"].as_str().map(|key| Some(key.to_owned())).ok_or(Problem::Offline);
    }
    Ok(None)
}

fn first_line(browser: &TcpStream) -> Option<String> {
    browser.set_nonblocking(false).ok()?;
    browser.set_read_timeout(Some(Duration::from_secs(1))).ok()?;
    let mut line = String::new();
    BufReader::new(browser.take(4096)).read_line(&mut line).ok()?;
    Some(line)
}

fn answer(browser: &mut TcpStream, status: &str, headers: &str) {
    let _ = write!(browser, "HTTP/1.1 {status}\r\n{headers}Content-Length: 0\r\nConnection: close\r\n\r\n");
}

/// The code in "GET /callback?code=...&state=... HTTP/1.1", if it's the answer to our own request.
fn code_in(line: &str, state: &str) -> Option<String> {
    let query = line.strip_prefix("GET /callback?")?.split(' ').next()?;
    let value = |name: &str| query.split('&').find_map(|part| part.strip_prefix(name)?.strip_prefix('='));
    (value("state")? == state).then(|| value("code").map(str::to_owned)).flatten()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_answer_to_our_own_login_counts() {
        assert_eq!(code_in("GET /callback?code=abc&state=mine HTTP/1.1\r\n", "mine").as_deref(), Some("abc"));
        for line in ["GET /callback?code=abc&state=other HTTP/1.1", "GET /callback?code=abc HTTP/1.1", "GET /favicon.ico HTTP/1.1", "", "POST /callback?code=a&state=mine"] {
            assert_eq!(code_in(line, "mine"), None, "{line}");
        }
    }
}
