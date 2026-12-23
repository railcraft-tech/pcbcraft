//! A conversation with one KiCad: envelopes, its token, and waiting while it is busy.

use std::fmt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};
use std::thread::sleep;
use std::time::{Duration, Instant};

use protobuf::well_known_types::any::Any;
use protobuf::{Message, MessageFull};

use crate::messages::base_commands::{GetKiCadBinaryPath, PathResponse};
use crate::messages::envelope::{ApiRequest, ApiResponse, ApiStatusCode};
use crate::transport::Connection;

/// Small requests take a millisecond. A dialog that is open in KiCad can hold
/// the answer back for as long as it stays open.
const PATIENCE: Duration = Duration::from_secs(5);
const RETRY: Duration = Duration::from_millis(200);

#[derive(Debug)]
pub(crate) enum ApiError {
    /// Nobody to talk to, or the line went dead.
    Lost(std::io::Error),
    /// KiCad was reached and said no.
    Refused {
        code: ApiStatusCode,
        message: String,
    },
    /// The answer does not read as what was asked for.
    Garbled(String),
}

impl ApiError {
    /// KiCad has no editor open that knows this request.
    pub fn unhandled(&self) -> bool {
        matches!(
            self,
            Self::Refused {
                code: ApiStatusCode::AS_UNHANDLED | ApiStatusCode::AS_UNIMPLEMENTED,
                ..
            }
        )
    }
}

impl fmt::Display for ApiError {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        use std::io::ErrorKind::{TimedOut, WouldBlock};
        match self {
            Self::Lost(err) if matches!(err.kind(), TimedOut | WouldBlock) => {
                out.write_str("KiCad does not answer. Close any dialog that is open in it")
            }
            Self::Lost(err) => write!(out, "no connection to KiCad: {err}"),
            Self::Refused { code, message } => match code {
                ApiStatusCode::AS_BUSY => out.write_str(
                    "KiCad is busy. Finish or cancel what is being drawn or dragged in it, and close \
                     its dialogs",
                ),
                ApiStatusCode::AS_NOT_READY => out.write_str("KiCad is still starting"),
                _ => write!(out, "KiCad refused: {message} ({code:?})"),
            },
            Self::Garbled(what) => write!(out, "KiCad's answer was not understood: {what}"),
        }
    }
}

impl std::error::Error for ApiError {}

#[derive(Debug)]
pub(crate) struct Session {
    connection: Connection,
    /// Unique for each session. KiCad keeps one open commit per name, also of
    /// a client that has died.
    client: String,
    /// Sent back with every request, so that a restarted KiCad refuses them.
    token: String,
}

impl Session {
    pub fn open(socket: &Path, token: &str) -> Result<Self, ApiError> {
        static OPENED: AtomicU32 = AtomicU32::new(0);
        Ok(Self {
            connection: Connection::open(socket, PATIENCE).map_err(ApiError::Lost)?,
            client: format!(
                "pcbcraft-{}-{}",
                std::process::id(),
                OPENED.fetch_add(1, Ordering::Relaxed)
            ),
            token: token.to_string(),
        })
    }

    /// The `kicad-cli` that belongs to this KiCad, when it is on this computer.
    pub fn cli(&mut self) -> Option<PathBuf> {
        let mut ask = GetKiCadBinaryPath::new();
        ask.binary_name = "kicad-cli".into();
        let answer: PathResponse = self.call(&ask).ok()?;
        let path = PathBuf::from(answer.path);
        path.is_file().then_some(path)
    }

    /// Ask, and wait a few seconds while KiCad is busy or starting.
    pub fn call<Answer: MessageFull>(
        &mut self,
        request: &impl MessageFull,
    ) -> Result<Answer, ApiError> {
        self.call_within(request, PATIENCE)
    }

    /// Like [`Self::call`], for requests that keep KiCad working.
    pub fn call_within<Answer: MessageFull>(
        &mut self,
        request: &impl MessageFull,
        timeout: Duration,
    ) -> Result<Answer, ApiError> {
        self.connection.wait_for(timeout).map_err(ApiError::Lost)?;
        let until = Instant::now() + PATIENCE;
        loop {
            match self.ask(request) {
                Err(ApiError::Refused {
                    code: ApiStatusCode::AS_BUSY | ApiStatusCode::AS_NOT_READY,
                    ..
                }) if Instant::now() < until => sleep(RETRY),
                answer => return answer,
            }
        }
    }

    fn ask<Answer: MessageFull>(&mut self, request: &impl MessageFull) -> Result<Answer, ApiError> {
        let garbled = |err: protobuf::Error| ApiError::Garbled(err.to_string());
        let mut envelope = ApiRequest::new();
        let header = envelope.header.mut_or_insert_default();
        header.client_name.clone_from(&self.client);
        header.kicad_token.clone_from(&self.token);
        envelope.message = Some(Any::pack(request).map_err(garbled)?).into();
        let bytes = envelope.write_to_bytes().map_err(garbled)?;
        let reply = self.connection.request(&bytes).map_err(ApiError::Lost)?;
        let reply = ApiResponse::parse_from_bytes(&reply).map_err(garbled)?;
        let code = reply.status.status.enum_value_or_default();
        if code != ApiStatusCode::AS_OK {
            return Err(ApiError::Refused {
                code,
                message: reply.status.error_message.clone(),
            });
        }
        if self.token.is_empty() {
            self.token.clone_from(&reply.header.kicad_token);
        }
        reply
            .message
            .unpack::<Answer>()
            .map_err(garbled)?
            .ok_or_else(|| {
                ApiError::Garbled(format!(
                    "{} instead of {}",
                    reply.message.type_url,
                    Answer::descriptor().full_name()
                ))
            })
    }
}
