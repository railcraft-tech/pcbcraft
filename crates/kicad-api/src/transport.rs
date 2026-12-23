//! The framing below KiCad's messages. KiCad listens with the NNG library; its
//! request and reply protocol over a Unix socket is small enough to speak here:
//!
//! - Both sides greet with 8 bytes: `\0SP\0`, the protocol number, and two zeros.
//! - A message is the byte 1, its length in 8 bytes, and the body. The body
//!   starts with the number of the request, whose highest bit is set.

use std::io;
use std::path::Path;
use std::time::Duration;

/// The length of a reply is KiCad's word. A board of a hundred megabytes fits.
const LONGEST_REPLY: u64 = 1 << 30;

const REQUESTER: u16 = 0x30;
const REPLIER: u16 = 0x31;

fn greeting(protocol: u16) -> [u8; 8] {
    let [high, low] = protocol.to_be_bytes();
    [0, b'S', b'P', 0, high, low, 0, 0]
}

fn invalid(message: impl Into<String>) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message.into())
}

#[cfg(unix)]
pub(crate) use unix::Connection;

#[cfg(unix)]
mod unix {
    use std::io::{Read, Write};
    use std::os::unix::net::UnixStream;

    use super::*;

    /// One connection. KiCad answers requests one after another.
    #[derive(Debug)]
    pub(crate) struct Connection {
        stream: UnixStream,
        sent: u32,
        /// A reply was cut short, so what comes next cannot be told apart.
        broken: bool,
    }

    impl Connection {
        /// Greets at once: a client that connects and stays silent is what
        /// KiCad handles worst.
        pub fn open(socket: &Path, timeout: Duration) -> io::Result<Self> {
            let mut stream = UnixStream::connect(socket)?;
            stream.set_read_timeout(Some(timeout))?;
            stream.set_write_timeout(Some(timeout))?;
            stream.write_all(&greeting(REQUESTER))?;
            let mut theirs = [0; 8];
            stream.read_exact(&mut theirs)?;
            if theirs != greeting(REPLIER) {
                return Err(invalid("what listens there is not KiCad"));
            }
            Ok(Self {
                stream,
                sent: 0,
                broken: false,
            })
        }

        /// How long to wait for the next answers.
        pub fn wait_for(&mut self, timeout: Duration) -> io::Result<()> {
            self.stream.set_read_timeout(Some(timeout))
        }

        pub fn request(&mut self, body: &[u8]) -> io::Result<Vec<u8>> {
            if self.broken {
                return Err(io::Error::new(
                    io::ErrorKind::NotConnected,
                    "the connection to KiCad was lost",
                ));
            }
            let answer = self.exchange(body);
            self.broken = answer.is_err();
            answer
        }

        fn exchange(&mut self, body: &[u8]) -> io::Result<Vec<u8>> {
            self.sent = (self.sent + 1) & 0x7fff_ffff;
            let number = (0x8000_0000 | self.sent).to_be_bytes();
            let mut frame = Vec::with_capacity(13 + body.len());
            frame.push(1);
            frame.extend((body.len() as u64 + 4).to_be_bytes());
            frame.extend(number);
            frame.extend(body);
            self.stream.write_all(&frame)?;

            let mut head = [0; 9];
            self.stream.read_exact(&mut head)?;
            let length = u64::from_be_bytes(head[1..].try_into().expect("8 bytes"));
            if head[0] != 1 || !(4..=LONGEST_REPLY).contains(&length) {
                return Err(invalid("KiCad sent a reply that is not a message"));
            }
            let mut reply = vec![0; length as usize];
            self.stream.read_exact(&mut reply)?;
            if reply[..4] != number {
                return Err(invalid("KiCad answered another request"));
            }
            reply.drain(..4);
            Ok(reply)
        }
    }
}

#[cfg(not(unix))]
#[derive(Debug)]
pub(crate) struct Connection;

/// KiCad on Windows listens on a named pipe, which is not supported yet.
#[cfg(not(unix))]
impl Connection {
    pub fn open(_: &Path, _: Duration) -> io::Result<Self> {
        Err(io::Error::new(
            io::ErrorKind::Unsupported,
            "KiCad's API is supported on Linux and macOS only",
        ))
    }

    pub fn wait_for(&mut self, _: Duration) -> io::Result<()> {
        Ok(())
    }

    pub fn request(&mut self, _: &[u8]) -> io::Result<Vec<u8>> {
        Err(io::ErrorKind::Unsupported.into())
    }
}

#[cfg(all(test, unix))]
mod tests {
    use std::io::{Read, Write};
    use std::os::unix::net::UnixListener;

    use super::*;
    use crate::fake::socket_path;

    /// Serves one connection with fixed bytes after the greeting and the request.
    fn answered_with(bytes: Vec<u8>) -> io::Result<Vec<u8>> {
        let socket = socket_path();
        let listener = UnixListener::bind(&socket).unwrap();
        let server = std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let mut greeted = [0; 8];
            stream.read_exact(&mut greeted).unwrap();
            assert_eq!(greeted, *b"\0SP\0\x00\x30\0\0");
            stream.write_all(&greeting(REPLIER)).unwrap();
            let mut request = [0; 9 + 4 + 2];
            stream.read_exact(&mut request).unwrap();
            assert_eq!(request, *b"\x01\0\0\0\0\0\0\0\x06\x80\0\0\x01hi");
            stream.write_all(&bytes).unwrap();
        });
        let mut connection = Connection::open(&socket, Duration::from_secs(5)).unwrap();
        let first = connection.request(b"hi");
        server.join().unwrap();
        if first.is_err() {
            assert!(connection.request(b"hi").is_err(), "a broken one stays so");
        }
        first
    }

    #[test]
    fn a_request_and_its_reply_are_framed_as_nng_does() {
        let reply = b"\x01\0\0\0\0\0\0\0\x07\x80\0\0\x01yes".to_vec();
        assert_eq!(answered_with(reply).unwrap(), b"yes");
    }

    #[test]
    fn a_reply_that_makes_no_sense_is_an_error() {
        for (bytes, why) in [
            (
                &b"\x01\0\0\0\0\0\0\0\x05\x80\0\0\x02x"[..],
                "another request",
            ),
            (
                &b"\x01\xff\0\0\0\0\0\0\x05\x80\0\0\x01x"[..],
                "not a message",
            ),
            (&b"\x01\0\0\0\0\0\0\0\x03\x80\0\0"[..], "not a message"),
        ] {
            let err = answered_with(bytes.to_vec()).unwrap_err();
            assert!(err.to_string().contains(why), "{err}");
        }
        let cut = answered_with(b"\x01\0\0\0\0\0\0\0\x09\x80\0\0\x01".to_vec()).unwrap_err();
        assert_eq!(cut.kind(), io::ErrorKind::UnexpectedEof);
    }
}
