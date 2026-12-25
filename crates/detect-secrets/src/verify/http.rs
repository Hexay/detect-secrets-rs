//! The requests that verifiers send, kept apart from sending them.

use std::sync::LazyLock;

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;

const FORM: &str = "application/x-www-form-urlencoded";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Request {
    pub method: &'static str,
    pub url: String,
    pub headers: Vec<(&'static str, String)>,
    pub body: String,
}

pub struct Response {
    pub status: u16,
    pub body: String,
}

/// `requests.exceptions.RequestException`.
pub struct Unreachable;

pub type Send<'a> = &'a dyn Fn(&Request) -> Result<Response, Unreachable>;

impl Request {
    pub fn get(url: impl Into<String>) -> Self {
        Request { method: "GET", url: url.into(), headers: Vec::new(), body: String::new() }
    }

    pub fn post_form(url: impl Into<String>, fields: &[(&str, &str)]) -> Self {
        let pairs: Vec<String> = fields.iter().map(|(k, v)| format!("{}={}", quote(k), quote(v))).collect();
        Request { method: "POST", body: pairs.join("&"), ..Request::get(url) }.header("Content-Type", FORM)
    }

    pub fn header(mut self, name: &'static str, value: impl Into<String>) -> Self {
        self.headers.push((name, value.into()));
        self
    }

    pub fn basic_auth(self, credentials: &str) -> Self {
        self.header("Authorization", format!("Basic {}", STANDARD.encode(credentials)))
    }
}

/// `urllib.parse.quote_plus`.
fn quote(text: &str) -> String {
    let mut out = String::new();
    for byte in text.bytes() {
        match byte {
            b'a'..=b'z' | b'A'..=b'Z' | b'0'..=b'9' | b'_' | b'.' | b'-' | b'~' => out.push(byte as char),
            b' ' => out.push('+'),
            _ => out += &format!("%{byte:02X}"),
        }
    }
    out
}

pub fn send(request: &Request) -> Result<Response, Unreachable> {
    static AGENT: LazyLock<ureq::Agent> =
        LazyLock::new(|| ureq::Agent::config_builder().http_status_as_error(false).build().new_agent());

    let mut builder = ureq::http::Request::builder().method(request.method).uri(&request.url);
    for (name, value) in &request.headers {
        builder = builder.header(*name, value);
    }
    let result = match request.method {
        "GET" => AGENT.run(builder.body(()).map_err(|_| Unreachable)?),
        _ => AGENT.run(builder.body(request.body.as_str()).map_err(|_| Unreachable)?),
    };
    let mut response = result.map_err(|_| Unreachable)?;
    let status = response.status().as_u16();
    let body = response.body_mut().read_to_string().map_err(|_| Unreachable)?;
    Ok(Response { status, body })
}
