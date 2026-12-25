//! Sends one operation to an app. Never retries: a retry could repeat a write.

use std::collections::{BTreeMap, BTreeSet};
use std::time::Duration;

use serde_json::Value;
use sha2::{Digest, Sha256};
use ureq::http;

use crate::compare::path::JsonPath;
use crate::scenario::{Operation, Scenario, Version};
use crate::trace::{Body, OpOutcome, SentRequest};

const BODY_LIMIT: u64 = 1 << 20;

#[derive(Debug, PartialEq, Eq, thiserror::Error)]
pub enum HttpFailure {
    #[error("no answer within the time limit")]
    Timeout,
    #[error("the connection failed: {0}")]
    Transport(String),
    #[error("the response is larger than {BODY_LIMIT} bytes")]
    TooLarge,
}

/// Values captured during one run.
#[derive(Debug, Default)]
pub struct Bindings {
    declared: BTreeSet<String>,
    values: BTreeMap<String, Value>,
    pub secrets: Vec<String>,
}

impl Bindings {
    pub fn new(s: &Scenario) -> Bindings {
        Bindings {
            declared: s
                .all_operations()
                .flat_map(|o| o.capture.keys().cloned())
                .collect(),
            ..Bindings::default()
        }
    }

    /// Replaces `{name}` in text. An error names the value that is missing.
    fn fill(&self, text: &str, form: impl Fn(&str) -> String) -> Result<String, String> {
        let mut result = String::new();
        let mut rest = text;
        while let Some(start) = rest.find('{') {
            result += &rest[..start];
            rest = &rest[start..];
            let name = rest[1..].split('}').next().unwrap_or_default();
            if self.declared.contains(name) {
                let value = self.values.get(name).ok_or(name)?;
                result += &form(&plain(value));
                rest = &rest[name.len() + 2..];
            } else {
                result.push('{');
                rest = &rest[1..];
            }
        }
        Ok(result + rest)
    }

    fn fill_json(&self, value: &Value) -> Result<Value, String> {
        Ok(match value {
            Value::String(text) => {
                // A string that is only a placeholder takes the captured value with its type.
                let name = text.strip_prefix('{').and_then(|t| t.strip_suffix('}'));
                match name.filter(|n| self.declared.contains(*n)) {
                    Some(name) => self.values.get(name).ok_or(name)?.clone(),
                    None => self.fill(text, str::to_string)?.into(),
                }
            }
            Value::Array(items) => Value::Array(
                items
                    .iter()
                    .map(|v| self.fill_json(v))
                    .collect::<Result<_, _>>()?,
            ),
            Value::Object(fields) => {
                let filled = fields
                    .iter()
                    .map(|(k, v)| Ok((k.clone(), self.fill_json(v)?)));
                Value::Object(filled.collect::<Result<_, String>>()?)
            }
            other => other.clone(),
        })
    }

    fn capture(&mut self, op: &Operation, headers: &http::HeaderMap, body: &Body) {
        for (name, capture) in &op.capture {
            let from_body = capture.path.as_ref().and_then(|path| match body {
                Body::Json(body) => JsonPath::parse(path).ok()?.get(body).cloned(),
                _ => None,
            });
            let header = |name: &String| Some(headers.get(name)?.to_str().ok()?.to_string());
            let value = from_body
                .or_else(|| capture.header.as_ref().and_then(header).map(Value::from))
                .or_else(|| Some(cookie(headers, capture.cookie.as_ref()?)?.into()));
            if let Some(value) = value.filter(|v| !v.is_null()) {
                if capture.is_secret() {
                    self.secrets.push(plain(&value));
                }
                self.values.insert(name.clone(), value);
            }
        }
    }
}

/// The value that the answer gives this cookie. The last one counts, as in a browser.
fn cookie(headers: &http::HeaderMap, name: &str) -> Option<String> {
    let all = headers.get_all("Set-Cookie").iter();
    all.rev()
        .filter_map(|h| h.to_str().ok()?.split(';').next()?.split_once('='))
        .find(|(n, _)| n.trim() == name)
        .map(|(_, value)| value.trim().to_string())
}

fn plain(value: &Value) -> String {
    value
        .as_str()
        .map_or_else(|| value.to_string(), str::to_string)
}

/// Encodes everything but letters, digits and `-._~`, so that a value stays one part of a path.
pub fn encode(text: &str) -> String {
    text.bytes()
        .map(|b| match b {
            b'-' | b'.' | b'_' | b'~' => char::from(b).to_string(),
            b if b.is_ascii_alphanumeric() => char::from(b).to_string(),
            b => format!("%{b:02X}"),
        })
        .collect()
}

/// The request with its captured values, or the name of the first one that is missing.
pub fn prepare(op: &Operation, v: Version, bindings: &Bindings) -> Result<SentRequest, String> {
    let request = op.request_for(v);
    Ok(SentRequest {
        method: request.method.clone(),
        path: bindings.fill(&request.path, encode)?,
        json: request
            .json
            .as_ref()
            .map(|j| bindings.fill_json(j))
            .transpose()?,
        headers: request
            .headers
            .iter()
            .map(|(name, value)| Ok((name.clone(), bindings.fill(value, str::to_string)?)))
            .collect::<Result<_, String>>()?,
    })
}

pub fn perform(
    op: &Operation,
    request: &SentRequest,
    base: &str,
    bindings: &mut Bindings,
    timeout: Duration,
) -> Result<OpOutcome, HttpFailure> {
    // A new agent for each request: no kept connections, cookies or redirects.
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .timeout_global(Some(timeout))
        .http_status_as_error(false)
        .allow_non_standard_methods(true)
        .max_redirects(0)
        .max_redirects_will_error(false)
        .max_idle_connections(0)
        .proxy(None)
        .build()
        .into();
    let transport = |e: &dyn std::fmt::Display| HttpFailure::Transport(e.to_string());
    let mut builder = http::Request::builder()
        .method(request.method.as_str())
        .uri(format!("{base}{}", request.path));
    for (name, value) in &request.headers {
        builder = builder.header(name, value);
    }
    let sent = match &request.json {
        None => agent.run(builder.body(()).map_err(|e| transport(&e))?),
        Some(json) => {
            let builder = builder.header("Content-Type", "application/json");
            let request = builder.body(json.to_string()).map_err(|e| transport(&e))?;
            agent.run(request)
        }
    };
    let mut response = sent.map_err(failure)?;
    let is_json = response
        .headers()
        .get("Content-Type")
        .and_then(|h| h.to_str().ok())
        .is_some_and(|h| h.to_lowercase().contains("json"));
    let bytes = response
        .body_mut()
        .with_config()
        .limit(BODY_LIMIT)
        .read_to_vec()
        .map_err(failure)?;
    let body = body(bytes, is_json);
    bindings.capture(op, response.headers(), &body);
    Ok(OpOutcome::Response {
        status: response.status().as_u16(),
        body,
    })
}

fn failure(e: ureq::Error) -> HttpFailure {
    match e {
        ureq::Error::Timeout(_) => HttpFailure::Timeout,
        ureq::Error::BodyExceedsLimit(_) => HttpFailure::TooLarge,
        other => HttpFailure::Transport(other.to_string()),
    }
}

fn body(bytes: Vec<u8>, is_json: bool) -> Body {
    if bytes.is_empty() {
        return Body::Empty;
    }
    if is_json && let Ok(value) = serde_json::from_slice(&bytes) {
        return Body::Json(value);
    }
    String::from_utf8(bytes).map_or_else(
        |e| Body::Opaque {
            sha256: Sha256::digest(e.as_bytes())
                .iter()
                .map(|b| format!("{b:02x}"))
                .collect(),
            len: e.as_bytes().len() as u64,
        },
        Body::Text,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scenario::testing::example;
    use serde_json::json;
    use std::io::{Read, Write};
    use std::net::TcpListener;
    use std::sync::mpsc;

    /// Answers one connection after another with these bytes and passes on what it received.
    fn server(answer: &'static str) -> (String, mpsc::Receiver<String>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        let (sender, received) = mpsc::channel();
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let mut stream = stream.unwrap();
                let mut request = Vec::new();
                let mut buffer = [0; 4096];
                // The one request sent here ends with its JSON body.
                while !request.ends_with(b"}") {
                    match stream.read(&mut buffer) {
                        Ok(n) if n > 0 => request.extend_from_slice(&buffer[..n]),
                        _ => break,
                    }
                }
                let _ = sender.send(String::from_utf8_lossy(&request).into_owned());
                if answer == "wait" {
                    std::thread::sleep(Duration::from_secs(3));
                }
                let _ = stream.write_all(answer.as_bytes());
            }
        });
        (base, received)
    }

    fn send(
        answer: &'static str,
    ) -> (
        Result<OpOutcome, HttpFailure>,
        Bindings,
        mpsc::Receiver<String>,
    ) {
        let (base, received) = server(answer);
        let s = example();
        let mut bindings = Bindings::new(&s);
        let request = prepare(&s.setup[0], Version::V1, &bindings).unwrap();
        let result = perform(
            &s.setup[0],
            &request,
            &base,
            &mut bindings,
            Duration::from_millis(700),
        );
        (result, bindings, received)
    }

    fn status_and_body(answer: &'static str) -> (u16, Body) {
        match send(answer).0.unwrap() {
            OpOutcome::Response { status, body } => (status, body),
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn cookies_and_headers_are_captured_as_secrets() {
        let mut s = example();
        let capture = json!({
            "session": {"cookie": "sid"}, "csrf": {"header": "X-CSRF"}, "page": {"header": "X-Page", "secret": false},
            "gone": {"cookie": "nope"},
        });
        s.setup[0].capture = serde_json::from_value(capture).unwrap();
        let mut bindings = Bindings::new(&s);
        let mut headers = http::HeaderMap::new();
        for (name, value) in [
            ("set-cookie", "sid=old; Path=/"),
            ("set-cookie", "other=1"),
            ("set-cookie", "sid=a=b; HttpOnly"),
            ("x-csrf", "c1"),
            ("x-page", "7"),
        ] {
            headers.append(name, value.parse().unwrap());
        }
        // The body is no JSON, which doesn't matter here.
        bindings.capture(&s.setup[0], &headers, &Body::Empty);
        assert_eq!(bindings.secrets, ["c1", "a=b"]);
        let mut op = s.setup[0].clone();
        op.request.headers = [("Cookie".to_string(), "sid={session}; p={page}".to_string())].into();
        let sent = prepare(&op, Version::V1, &bindings).unwrap();
        assert_eq!(sent.headers["Cookie"], "sid=a=b; p=7");
        op.request.headers = [("Cookie".to_string(), "{gone}".to_string())].into();
        assert_eq!(prepare(&op, Version::V1, &bindings).unwrap_err(), "gone");
    }

    #[test]
    fn every_status_is_an_observation() {
        assert_eq!(
            status_and_body("HTTP/1.1 200 OK\r\nContent-Length: 0\r\n\r\n").0,
            200
        );
        assert_eq!(
            status_and_body("HTTP/1.1 404 No\r\nContent-Length: 0\r\n\r\n").0,
            404
        );
        assert_eq!(
            status_and_body("HTTP/1.1 500 No\r\nContent-Length: 0\r\n\r\n").0,
            500
        );
        assert_eq!(
            status_and_body("HTTP/1.1 302 Go\r\nLocation: /x\r\nContent-Length: 0\r\n\r\n").0,
            302
        );
    }

    #[test]
    fn bodies_are_read_for_what_they_are() {
        assert_eq!(
            status_and_body("HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: 9\r\n\r\n{\"n\":1.0}").1,
            Body::Json(serde_json::from_str("{\"n\":1.0}").unwrap())
        );
        assert_eq!(
            status_and_body(
                "HTTP/1.1 200 OK\r\nContent-Type: text/html\r\nContent-Length: 4\r\n\r\n<p/>"
            )
            .1,
            Body::Text("<p/>".into())
        );
        assert_eq!(
            status_and_body(
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: 2\r\n\r\n{x"
            )
            .1,
            Body::Text("{x".into())
        );
        assert_eq!(
            status_and_body("HTTP/1.1 204 No Content\r\n\r\n").1,
            Body::Empty
        );
    }

    #[test]
    fn failures_are_told_apart_and_never_retried() {
        let (result, _, received) = send("wait");
        assert_eq!(result.unwrap_err(), HttpFailure::Timeout);
        std::thread::sleep(Duration::from_millis(300));
        assert_eq!(received.try_iter().count(), 1);

        let (result, _, received) = send("");
        assert!(matches!(result.unwrap_err(), HttpFailure::Transport(_)));
        std::thread::sleep(Duration::from_millis(300));
        assert_eq!(received.try_iter().count(), 1);

        let s = example();
        let mut bindings = Bindings::new(&s);
        let request = prepare(&s.setup[0], Version::V1, &bindings).unwrap();
        let closed = format!(
            "http://{}",
            TcpListener::bind("127.0.0.1:0")
                .unwrap()
                .local_addr()
                .unwrap()
        );
        let result = perform(
            &s.setup[0],
            &request,
            &closed,
            &mut bindings,
            Duration::from_secs(1),
        );
        assert!(
            matches!(result, Err(HttpFailure::Transport(_))),
            "{result:?}"
        );
    }

    #[test]
    fn a_response_over_the_limit_is_refused() {
        let big: String = format!(
            "HTTP/1.1 200 OK\r\nContent-Length: {}\r\n\r\n{}",
            BODY_LIMIT + 1,
            "x".repeat(BODY_LIMIT as usize + 1)
        );
        let (result, ..) = send(Box::leak(big.into_boxed_str()));
        assert_eq!(result.unwrap_err(), HttpFailure::TooLarge);
    }

    #[test]
    fn captures_fill_paths_and_bodies() {
        let answer = "HTTP/1.1 201 OK\r\nContent-Type: application/json\r\nContent-Length: 12\r\n\r\n{\"id\":\"a/b\"}";
        let (_, bindings, received) = send(answer);
        assert!(received.recv().unwrap().contains("Ada Q7"));
        let s = example();
        let mut read = s.operations[1].clone();
        assert_eq!(
            prepare(&read, Version::V1, &bindings).unwrap().path,
            "/customers/a%2Fb"
        );
        read.request.json = Some(json!({"id": "{customer}", "text": "is {customer}, not {other}"}));
        let sent = prepare(&read, Version::V1, &bindings)
            .unwrap()
            .json
            .unwrap();
        assert_eq!(sent, json!({"id": "a/b", "text": "is a/b, not {other}"}));
    }

    #[test]
    fn a_missing_capture_is_named() {
        let s = example();
        let missing = prepare(&s.operations[1], Version::V1, &Bindings::new(&s)).unwrap_err();
        assert_eq!(missing, "customer");
    }
}
