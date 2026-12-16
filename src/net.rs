//! HTTP, for talking to library services and Adobe.

use crate::{Error, Result};
use std::{
    io::{self, Read, Write},
    time::Duration,
};
use ureq::{Agent, Body, http::Response};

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
