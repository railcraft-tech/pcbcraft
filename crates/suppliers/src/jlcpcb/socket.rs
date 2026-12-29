//! Questions go out as requests, and the answers come back on a WebSocket.

use std::io::ErrorKind;
use std::net::{SocketAddr, TcpStream, ToSocketAddrs};
use std::sync::mpsc;
use std::time::{Duration, Instant};

use anyhow::{bail, ensure, Context, Result};
use serde_json::{json, Value};
use tungstenite::client::IntoClientRequest;
use tungstenite::http::HeaderValue;
use tungstenite::stream::MaybeTlsStream;
use tungstenite::{Message, WebSocket};

use super::ask;
use super::lines::Request;
use crate::http::CLIENT;
use crate::unique::unique;

const HOST: &str = "tools.jlc.com";
const CALCULATE: &str = "jlcTools/impedance/calc";
/// The way to the server loses packets: it opens in one second, or in five, or
/// not at all, and that is by chance. So another try starts beside a slow one.
const NEXT_TRY: Duration = Duration::from_millis(2500);
const SIDE_BY_SIDE: usize = 3;
const OPENS: Duration = Duration::from_secs(15);
/// An answer takes one or two seconds, or is lost. This is since the last one.
const ANSWERS: Duration = Duration::from_secs(6);
const TRIES: usize = 3;

/// The way to the calculator and back.
pub trait Wire {
    fn send(&mut self, request: &Request, id: &str) -> Result<()>;

    /// The next answer to anybody. `None` when there was none in this time.
    fn next(&mut self, limit: Duration) -> Result<Option<Value>>;
}

pub struct Socket {
    /// The server sends the answers to who has this name.
    name: String,
    socket: WebSocket<MaybeTlsStream<TcpStream>>,
    /// The same connection, to set how long to wait.
    tcp: TcpStream,
}

impl Socket {
    /// The first connection that opens.
    pub fn open() -> Result<Self> {
        let all: Vec<SocketAddr> = (HOST, 443).to_socket_addrs()?.collect();
        ensure!(!all.is_empty(), "{HOST} has no address");
        let addresses = all.into_iter().cycle();
        let tries = addresses.map(|address| move || Self::open_at(address));
        first(tries.take(SIDE_BY_SIDE), NEXT_TRY, OPENS)
            .with_context(|| format!("no connection to {HOST}"))
    }

    fn open_at(address: SocketAddr) -> Result<Self> {
        let name = unique();
        let url = format!("wss://{HOST}/jlcTools/webSocket/{name}");
        let mut request = url.into_client_request()?;
        let headers = request.headers_mut();
        headers.insert("User-Agent", HeaderValue::from_static(CLIENT));
        let tcp = TcpStream::connect_timeout(&address, OPENS)?;
        tcp.set_read_timeout(Some(OPENS))?;
        tcp.set_write_timeout(Some(OPENS))?;
        let same = tcp.try_clone()?;
        // An error of the handshake holds the whole connection.
        let opened = tungstenite::client_tls(request, tcp);
        let (socket, _) = opened.map_err(|err| anyhow::anyhow!("{err}"))?;
        Ok(Self {
            name,
            socket,
            tcp: same,
        })
    }
}

/// Starts one try after the other, each when those before it have failed or took
/// too long, and hands back what is there first. What comes later is dropped.
fn first<T: Send + 'static>(
    tries: impl Iterator<Item = impl FnOnce() -> Result<T> + Send + 'static>,
    next: Duration,
    limit: Duration,
) -> Result<T> {
    let end = Instant::now() + limit;
    let (sender, receiver) = mpsc::channel();
    let mut last = None;
    let mut running = 0;
    for own in tries {
        let sender = sender.clone();
        std::thread::spawn(move || sender.send(own()));
        running += 1;
        match receiver.recv_timeout(next) {
            Ok(Ok(own)) => return Ok(own),
            Ok(Err(err)) => {
                running -= 1;
                last = Some(err);
            }
            Err(_) => {}
        }
    }
    while running > 0 {
        let left = end.saturating_duration_since(Instant::now());
        match receiver.recv_timeout(left) {
            Ok(Ok(own)) => return Ok(own),
            Ok(Err(err)) => last = Some(err),
            Err(_) => bail!("it did not open in {} s", limit.as_secs()),
        }
        running -= 1;
    }
    Err(last.unwrap_or_else(|| anyhow::anyhow!("nothing was tried")))
}

impl Wire for Socket {
    fn send(&mut self, request: &Request, id: &str) -> Result<()> {
        let body = json!({
            "accessId": id,
            "impedance_calc_mark": request.mark,
            // The page sends the MD5 of an empty text, whatever it asks.
            "paramMd5": "d41d8cd98f00b204e9800998ecf8427e",
            "impedance_calc_arg": request.args,
            "uuid": self.name,
        });
        ask(CALCULATE, &body).map(drop)
    }

    fn next(&mut self, limit: Duration) -> Result<Option<Value>> {
        let end = Instant::now() + limit;
        loop {
            let left = end.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return Ok(None);
            }
            self.tcp.set_read_timeout(Some(left))?;
            match self.socket.read() {
                Ok(Message::Text(text)) => {
                    if let Ok(own) = serde_json::from_str(text.as_str()) {
                        return Ok(Some(own));
                    }
                }
                Ok(Message::Close(_)) => bail!("the server closed the connection"),
                Ok(_) => {}
                Err(tungstenite::Error::Io(err))
                    if matches!(err.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut) =>
                {
                    return Ok(None)
                }
                Err(err) => return Err(err.into()),
            }
        }
    }
}

/// The answer to each request, in their order. What gets none is asked again
/// on a new connection. The outer error: there is no connection at all. A
/// connection that still works stays in `kept` for the next questions.
pub fn answers<W: Wire>(
    kept: &mut Option<W>,
    open: impl Fn() -> Result<W>,
    requests: &[Request],
) -> Result<Vec<Result<Value>>> {
    let mut found: Vec<Option<Result<Value>>> = requests.iter().map(|_| None).collect();
    let mut trouble = None;
    for _ in 0..TRIES {
        match round(kept, &open, requests, &mut found) {
            Ok(()) => trouble = None,
            Err(err) => trouble = Some(err),
        }
        if found.iter().all(Option::is_some) {
            break;
        }
    }
    if let Some(err) = trouble {
        if found.iter().all(Option::is_none) {
            return Err(err).context("the calculator of JLCPCB does not answer");
        }
    }
    let own = found.into_iter().map(|own| {
        own.unwrap_or_else(|| Err(anyhow::anyhow!("the calculator of JLCPCB sent no answer")))
    });
    Ok(own.collect())
}

fn round<W: Wire>(
    kept: &mut Option<W>,
    open: impl Fn() -> Result<W>,
    requests: &[Request],
    found: &mut [Option<Result<Value>>],
) -> Result<()> {
    let mut wire = kept.take().map_or_else(open, Ok)?;
    let mut waiting: Vec<(String, usize)> = Vec::new();
    for (index, request) in requests.iter().enumerate() {
        if found[index].is_none() {
            let id = unique();
            wire.send(request, &id)?;
            waiting.push((id, index));
        }
    }
    while !waiting.is_empty() {
        let Some(mut own) = wire.next(ANSWERS)? else {
            return Ok(());
        };
        let place = waiting.iter().position(|(id, _)| own["accessId"] == **id);
        // Another one is for a question that nobody waits for any more.
        let Some(place) = place else { continue };
        let (_, index) = waiting.swap_remove(place);
        found[index] = Some(match own["impedance_calc_status"].as_i64() {
            Some(0) => Ok(own["impedance_calc_result"].take()),
            _ => {
                let why = own["impedance_calc_error_msg"].as_str();
                let why = why
                    .filter(|own| !own.is_empty())
                    .unwrap_or("no reason given");
                Err(anyhow::anyhow!("the calculator of JLCPCB failed: {why}"))
            }
        });
    }
    *kept = Some(wire);
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::cell::{Cell, RefCell};
    use std::collections::VecDeque;

    use super::*;

    /// Answers the marks that it knows, in the wrong order and with others
    /// between them.
    struct Fake<'a> {
        sent: &'a RefCell<Vec<String>>,
        knows: &'a [&'a str],
        answers: VecDeque<Value>,
    }

    impl Wire for Fake<'_> {
        fn send(&mut self, request: &Request, id: &str) -> Result<()> {
            self.sent.borrow_mut().push(request.mark.clone());
            if self.knows.contains(&request.mark.as_str()) {
                let status = i64::from(request.mark == "bad");
                self.answers.push_front(json!({
                    "accessId": id,
                    "impedance_calc_status": status,
                    "impedance_calc_error_msg": "too thin",
                    "impedance_calc_result": {"dImpedance": request.args["Zo"]},
                }));
                self.answers
                    .push_front(json!({"accessId": "of somebody else"}));
            }
            Ok(())
        }

        fn next(&mut self, _: Duration) -> Result<Option<Value>> {
            Ok(self.answers.pop_front())
        }
    }

    fn requests(marks: &[&str]) -> Vec<Request> {
        let own = marks.iter().enumerate().map(|(index, mark)| Request {
            mark: mark.to_string(),
            args: json!({"Zo": index}),
        });
        own.collect()
    }

    #[test]
    fn answers_find_their_questions() {
        let sent = RefCell::default();
        let open = || {
            Ok(Fake {
                sent: &sent,
                knows: &["a", "b", "bad"],
                answers: VecDeque::new(),
            })
        };
        let own = answers(&mut None, open, &requests(&["a", "bad", "b"])).unwrap();
        assert_eq!(own[0].as_ref().unwrap()["dImpedance"], 0);
        assert!(own[1]
            .as_ref()
            .unwrap_err()
            .to_string()
            .contains("too thin"));
        assert_eq!(own[2].as_ref().unwrap()["dImpedance"], 2);
        assert_eq!(sent.borrow().len(), 3);
    }

    #[test]
    fn only_what_got_no_answer_is_asked_again() {
        let sent = RefCell::default();
        let open = || {
            Ok(Fake {
                sent: &sent,
                knows: &["a"],
                answers: VecDeque::new(),
            })
        };
        let own = answers(&mut None, open, &requests(&["a", "lost"])).unwrap();
        assert!(own[0].is_ok());
        assert!(own[1]
            .as_ref()
            .unwrap_err()
            .to_string()
            .contains("no answer"));
        assert_eq!(*sent.borrow(), ["a", "lost", "lost", "lost"]);
    }

    #[test]
    fn a_connection_that_does_not_open_is_tried_again() {
        let tries = Cell::new(0);
        let sent = RefCell::default();
        let open = |good_at: usize| {
            tries.set(tries.get() + 1);
            if tries.get() < good_at {
                bail!("timed out");
            }
            Ok(Fake {
                sent: &sent,
                knows: &["a"],
                answers: VecDeque::new(),
            })
        };
        assert!(answers(&mut None, || open(2), &requests(&["a"])).unwrap()[0].is_ok());
        tries.set(0);
        let err = answers(&mut None, || open(9), &requests(&["a"])).unwrap_err();
        assert!(format!("{err:#}").contains("timed out"), "{err:#}");
        assert_eq!(tries.get(), TRIES);
    }

    #[test]
    fn a_connection_serves_the_next_questions_too() {
        let opened = Cell::new(0);
        let sent = RefCell::default();
        let open = || {
            opened.set(opened.get() + 1);
            Ok(Fake {
                sent: &sent,
                knows: &["a"],
                answers: VecDeque::new(),
            })
        };
        let mut kept = None;
        assert!(answers(&mut kept, open, &requests(&["a"])).unwrap()[0].is_ok());
        assert!(answers(&mut kept, open, &requests(&["a"])).unwrap()[0].is_ok());
        assert_eq!(opened.get(), 1);
        // One that did not answer is not used again.
        assert!(answers(&mut kept, open, &requests(&["lost"])).unwrap()[0].is_err());
        assert_eq!(opened.get(), TRIES);
        assert!(kept.is_none());
    }

    #[test]
    fn a_slow_try_gets_company_and_a_failed_one_a_successor() {
        let run = |all: &[(u64, Option<u32>)], limit| {
            let all = all.to_vec().into_iter().map(|(wait, own)| {
                move || {
                    std::thread::sleep(Duration::from_millis(wait));
                    own.context("refused")
                }
            });
            let start = Instant::now();
            let own = first(all, Duration::from_millis(50), Duration::from_millis(limit));
            (own.map_err(|err| err.to_string()), start.elapsed())
        };
        let (own, took) = run(&[(2000, Some(1)), (10, Some(2))], 3000);
        assert_eq!(own, Ok(2));
        assert!(took < Duration::from_millis(1000), "{took:?}");
        assert_eq!(run(&[(0, None), (0, Some(2))], 3000).0, Ok(2));
        // A slow one can still be the only one.
        assert_eq!(run(&[(200, Some(1)), (0, None)], 3000).0, Ok(1));
        assert_eq!(run(&[(0, None), (0, None)], 3000).0, Err("refused".into()));
        let (own, _) = run(&[(2000, Some(1))], 100);
        assert!(own.unwrap_err().contains("did not open"));
    }
}
