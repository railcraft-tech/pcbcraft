//! A KiCad for tests: speaks the framing and answers with what a test says.

use std::cell::RefCell;
use std::io::{Read, Write};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::PathBuf;
use std::sync::atomic::{AtomicU32, Ordering};

use protobuf::well_known_types::any::Any;
use protobuf::{Message, MessageFull};

use crate::messages::envelope::{ApiRequest, ApiResponse, ApiStatusCode};

/// The sockets of one test. They go when it ends, because each test has a thread
/// of its own.
#[derive(Default)]
struct Sockets(Vec<PathBuf>);

impl Drop for Sockets {
    fn drop(&mut self) {
        for path in &self.0 {
            let _ = std::fs::remove_file(path);
        }
    }
}

/// A new path, short enough for a socket.
pub(crate) fn socket_path() -> PathBuf {
    static USED: AtomicU32 = AtomicU32::new(0);
    thread_local!(static SOCKETS: RefCell<Sockets> = RefCell::default());
    let number = USED.fetch_add(1, Ordering::Relaxed);
    let path = std::env::temp_dir().join(format!("pcbcraft-{}-{number}.sock", std::process::id()));
    let _ = std::fs::remove_file(&path);
    SOCKETS.with_borrow_mut(|own| own.0.push(path.clone()));
    path
}

pub(crate) type Answer = Result<Any, (ApiStatusCode, &'static str)>;

pub(crate) fn answer(message: &impl MessageFull) -> Answer {
    Ok(Any::pack(message).unwrap())
}

/// Serves every connection until the test process ends.
pub(crate) fn serve(respond: impl Fn(&ApiRequest) -> Answer + Send + Sync + 'static) -> PathBuf {
    let socket = socket_path();
    let listener = UnixListener::bind(&socket).unwrap();
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            // A client that leaves ends only its own connection.
            let _ = converse(stream.unwrap(), &respond);
        }
    });
    socket
}

fn converse(
    mut stream: UnixStream,
    respond: &impl Fn(&ApiRequest) -> Answer,
) -> std::io::Result<()> {
    stream.read_exact(&mut [0; 8])?;
    stream.write_all(b"\0SP\0\x00\x31\0\0")?;
    loop {
        let mut head = [0; 13];
        stream.read_exact(&mut head)?;
        let length = u64::from_be_bytes(head[1..9].try_into().unwrap()) as usize - 4;
        let mut body = vec![0; length];
        stream.read_exact(&mut body)?;
        let request = ApiRequest::parse_from_bytes(&body).unwrap();
        let mut reply = ApiResponse::new();
        reply.header.mut_or_insert_default().kicad_token = "token".into();
        let status = reply.status.mut_or_insert_default();
        match respond(&request) {
            Ok(message) => {
                status.status = ApiStatusCode::AS_OK.into();
                reply.message = Some(message).into();
            }
            Err((code, message)) => {
                status.status = code.into();
                status.error_message = message.into();
            }
        }
        let reply = reply.write_to_bytes().unwrap();
        stream.write_all(&[1])?;
        stream.write_all(&(reply.len() as u64 + 4).to_be_bytes())?;
        stream.write_all(&head[9..])?;
        stream.write_all(&reply)?;
    }
}
