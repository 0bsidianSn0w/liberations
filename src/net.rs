//! HTTP, for talking to library services and Adobe.

use crate::{Error, Result};
use serde_json::Value;
use std::{
    collections::BTreeMap,
    io::{self, Read, Write},
    time::Duration,
};
use ureq::{
    Agent, Body, Cookie,
    http::{Request, Response, Uri},
};

const MAX_ANSWER: u64 = 16 << 20;

pub struct Net {
    agent: Agent,
}

impl Default for Net {
    fn default() -> Self {
        let config = Agent::config_builder()
            .user_agent(concat!("Liberations/", env!("CARGO_PKG_VERSION")))
            .http_status_as_error(false)
            .timeout_connect(Some(Duration::from_secs(15)))
            .timeout_recv_response(Some(Duration::from_secs(60)))
            .timeout_per_read(Some(Duration::from_secs(30)))
            .build();
        Net { agent: config.into() }
    }
}

impl Net {
    pub fn get(&self, url: &str) -> Result<String> {
        text(self.agent.get(url).call()?)
    }

    pub fn post(&self, url: &str, kind: &str, body: &str) -> Result<String> {
        text(self.agent.post(url).content_type(kind).send(body)?)
    }

    /// For when all that matters about the answer is whether it went well.
    pub fn tell(&self, url: &str, kind: &str, body: &str) -> Result<()> {
        let status = self.agent.post(url).content_type(kind).send(body)?.status();
        if status.is_success() { Ok(()) } else { Err(Error::Service(format!("status {}", status.as_u16()))) }
    }

    /// For services that speak JSON, where the status matters as well as the answer.
    pub fn json(
        &self,
        method: &str,
        url: &str,
        headers: &[(&str, &str)],
        body: Option<&Value>,
    ) -> Result<(u16, String)> {
        let mut request = Request::builder().method(method).uri(url).header("Accept", "application/json");
        for (name, value) in headers {
            request = request.header(*name, *value);
        }
        let wrong = |e: ureq::http::Error| Error::Service(e.to_string());
        let answer = match body {
            Some(body) => {
                let request = request.header("Content-Type", "application/json");
                self.agent.run(request.body(body.to_string()).map_err(wrong)?)?
            }
            None if method == "PUT" => {
                // Otherwise the nothing is sent in chunks, which not every server waits for.
                let request = request.header("Content-Length", "0");
                self.agent.run(request.body(()).map_err(wrong)?)?
            }
            None => self.agent.run(request.body(()).map_err(wrong)?)?,
        };
        let status = answer.status().as_u16();
        Ok((status, answer.into_body().into_with_config().limit(MAX_ANSWER).read_to_string()?))
    }

    /// Everything remembered, which is only ever one site's worth.
    pub fn cookies(&self) -> BTreeMap<String, String> {
        self.agent.cookie_jar_lock().iter().map(|c| (c.name().to_owned(), c.value().to_owned())).collect()
    }

    pub fn set_cookies(&self, url: &str, cookies: &BTreeMap<String, String>) -> Result<()> {
        let uri: Uri = url.parse().map_err(|_| Error::Service("a bad address".into()))?;
        let mut jar = self.agent.cookie_jar_lock();
        for (name, value) in cookies {
            jar.insert(Cookie::parse(format!("{name}={value}; Path=/"), &uri)?, &uri)?;
        }
        Ok(())
    }

    pub fn download(&self, url: &str, limit: u64, out: &mut impl Write) -> Result<()> {
        let answer = self.agent.get(url).call()?;
        if !answer.status().is_success() {
            return Err(Error::Service(format!("status {}", answer.status().as_u16())));
        }
        let mut body = answer.into_body().into_reader().take(limit + 1);
        let size = io::copy(&mut body, out).map_err(|e| match e.kind() {
            // Running out of space is about the Kindle. Anything else is about the connection.
            io::ErrorKind::StorageFull => Error::Io(e),
            _ => Error::Offline,
        })?;
        if size > limit { Err(Error::damaged("too big")) } else { Ok(()) }
    }
}

/// Adobe explains itself in the body of a failure, so the body counts whatever the status.
fn text(answer: Response<Body>) -> Result<String> {
    let status = answer.status();
    let body = answer.into_body().into_with_config().limit(MAX_ANSWER).read_to_string()?;
    if body.is_empty() && !status.is_success() {
        return Err(Error::Service(format!("status {}", status.as_u16())));
    }
    Ok(body)
}

impl From<ureq::Error> for Error {
    fn from(e: ureq::Error) -> Self {
        match e {
            ureq::Error::Io(_)
            | ureq::Error::Timeout(_)
            | ureq::Error::HostNotFound
            | ureq::Error::ConnectionFailed => Error::Offline,
            e => Error::Service(e.to_string()),
        }
    }
}
