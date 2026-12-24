//! A file fetched off the web for the window: a picture a markdown file
//! shows from an address (`![](https://…)`, `<img src="https://…">`),
//! which gpui asks for through the app's HTTP client (`fetch.rs`). Only a
//! GET, and nothing is sent with it.

use std::io::Read;
use std::time::Duration;

/// The most of a body that is read: past it a file is no picture to show
/// in a pane.
pub const MOST: u64 = 64 << 20;

/// What a GET answered.
pub struct Fetched {
    pub status: u16,
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
}

/// GET `url`, following its redirects. An answer of any status is
/// returned as it is; an error is the network's.
pub fn get(url: &str) -> Result<Fetched, String> {
    let agent = ureq::AgentBuilder::new()
        .redirects(8)
        .timeout_connect(Duration::from_secs(10))
        .timeout_read(Duration::from_secs(30))
        .user_agent(&user_agent())
        .build();
    let response = match agent.get(url).call() {
        Ok(r) => r,
        Err(ureq::Error::Status(_, r)) => r,
        Err(e) => return Err(e.to_string()),
    };
    let status = response.status();
    let headers = response.headers_names().into_iter().filter_map(|name| response.header(&name).map(|value| (name.clone(), value.to_string()))).collect();
    let mut body = Vec::new();
    response.into_reader().take(MOST).read_to_end(&mut body).map_err(|e| e.to_string())?;
    Ok(Fetched { status, headers, body })
}

/// The product and its version, and nothing of the person's.
fn user_agent() -> String {
    let p = crate::product();
    format!("{}/{}", p.name.to_lowercase().replace(' ', "-"), p.version)
}

/// What fetches a pack: a longer wait for each part than a picture's.
pub(crate) fn agent(follow: bool) -> ureq::Agent {
    ureq::AgentBuilder::new().redirects(if follow { 8 } else { 0 }).timeout_connect(Duration::from_secs(10)).timeout_read(Duration::from_secs(60)).user_agent(&user_agent()).build()
}

pub(crate) fn describe(e: ureq::Error) -> String {
    match e {
        ureq::Error::Status(code, _) => format!("GitHub answered {code}"),
        ureq::Error::Transport(t) => match t.kind() {
            ureq::ErrorKind::Dns => "no network (the address could not be resolved)".to_string(),
            ureq::ErrorKind::ConnectionFailed | ureq::ErrorKind::Io => "no network (the connection failed)".to_string(),
            _ => t.to_string(),
        },
    }
}
