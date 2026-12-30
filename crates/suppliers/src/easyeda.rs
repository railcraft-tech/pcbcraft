//! Public EasyEDA component drawings. The Pro API is not used.

use std::path::PathBuf;
use std::sync::{Mutex, PoisonError};
use std::time::Duration;

use anyhow::{anyhow, bail, Context, Result};
use pcbcraft_application::ports::{CadDocument, EasyedaCad};
use serde_json::{json, Value};

use crate::cache::{Cache, DAY};

const USER_AGENT: &str = "Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/120.0.0.0 Safari/537.36";
/// How long a drawing is kept. It seldom changes, and asking for the parts of a
/// whole board again is what EasyEDA refuses.
const DRAWINGS: Duration = Duration::from_secs(30 * DAY.as_secs());
/// How long it is kept that EasyEDA has nothing: new drawings come every day.
const NOTHING: Duration = DAY;

/// What a server says to one request.
enum Answer {
    Body(Vec<u8>),
    Missing,
    /// Not for this one, but for all requests of this address, with the code.
    Refused(u16),
}

type Fetch = fn(&str) -> Result<Answer>;

pub struct EasyedaClient {
    cache: Cache,
    fetch: Fetch,
    /// The code of a refusal. More requests would only make it longer.
    refused: Mutex<Option<u16>>,
}

impl EasyedaClient {
    /// Answers are kept in `cache`, so a list that was refused half way goes on
    /// from there.
    pub fn new(cache: PathBuf) -> Self {
        Self {
            cache: Cache {
                dir: cache,
                refresh: false,
            },
            fetch: request,
            refused: Mutex::default(),
        }
    }

    /// What `read` makes of the answer, from the cache or from the server.
    /// `null` stands for a server that has nothing.
    fn ask(&self, url: &str, read: impl FnOnce(Vec<u8>) -> Result<Value>) -> Result<Value> {
        let question = json!({ "url": url });
        if let Some(kept) = self.cache.get(&question, DRAWINGS) {
            if !kept.answer.is_null() || self.cache.get(&question, NOTHING).is_some() {
                return Ok(kept.answer);
            }
        }
        let answer = match self.body(url)? {
            Some(body) => read(body)?,
            None => Value::Null,
        };
        self.cache.put(&question, &answer);
        Ok(answer)
    }

    fn body(&self, url: &str) -> Result<Option<Vec<u8>>> {
        let mut refused = self.refused.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(code) = *refused {
            bail!("not asked, because EasyEDA refuses requests for now (HTTP {code})");
        }
        match (self.fetch)(url)? {
            Answer::Body(body) => Ok(Some(body)),
            Answer::Missing => Ok(None),
            Answer::Refused(code) => {
                *refused = Some(code);
                bail!("EasyEDA refuses requests from this address for now (HTTP {code}). What came before is kept, so do the same again in five minutes, and it goes on from there")
            }
        }
    }

    fn text(&self, url: &str, is_good: impl FnOnce(&str) -> bool) -> Result<Option<String>> {
        let read = |body: Vec<u8>| {
            let text = String::from_utf8_lossy(&body).into_owned();
            Ok(if is_good(&text) {
                json!(text)
            } else {
                Value::Null
            })
        };
        Ok(match self.ask(url, read)? {
            Value::String(text) => Some(text),
            _ => None,
        })
    }
}

impl EasyedaCad for EasyedaClient {
    fn component(&self, lcsc: &str) -> Result<CadDocument> {
        let url = format!("https://easyeda.com/api/products/{lcsc}/components");
        Ok(match self.ask(&url, |body| component(&body))? {
            Value::Null => CadDocument::Missing,
            found => CadDocument::Found(found),
        })
    }

    fn step(&self, uuid: &str) -> Result<Option<Vec<u8>>> {
        let url = format!("https://modules.easyeda.com/qAxj6KHrDKw4blvCG8QJPs7Y/{uuid}");
        Ok(self.text(&url, is_step)?.map(String::into_bytes))
    }

    fn obj(&self, uuid: &str) -> Result<Option<String>> {
        let url = format!("https://modules.easyeda.com/3dmodel/{uuid}");
        self.text(&url, is_obj)
    }
}

fn is_step(text: &str) -> bool {
    text.chars()
        .take(512)
        .collect::<String>()
        .contains("ISO-10303-21")
}

fn is_obj(text: &str) -> bool {
    text.lines()
        .any(|line| line.split_whitespace().next() == Some("v"))
}

/// The drawing out of its answer, or `null` when there is none for the number.
fn component(body: &[u8]) -> Result<Value> {
    let mut value: Value = serde_json::from_slice(body).context("EasyEDA response was not JSON")?;
    match value["success"].as_bool() {
        Some(true) if value["result"].is_object() => Ok(value["result"].take()),
        Some(true) => Ok(Value::Null),
        Some(false) if value["code"] == 404 || value["code"] == "404" => Ok(Value::Null),
        Some(false) => {
            let message = value["message"].as_str();
            Err(anyhow!(
                "{}",
                message.unwrap_or("EasyEDA refused the component")
            ))
        }
        None => Err(anyhow!("EasyEDA response has no success flag")),
    }
}

fn request(url: &str) -> Result<Answer> {
    let sent = crate::http::send_with_retry(
        || {
            crate::http::agent()
                .get(url)
                .timeout(Duration::from_secs(120))
                .set("User-Agent", USER_AGENT)
                .set("Accept", "application/json, text/javascript, */*; q=0.01")
                .set("Referer", "https://easyeda.com/")
                .set("Accept-Encoding", "identity")
        },
        None,
    );
    match sent.map_err(|err| *err) {
        Ok(response) => crate::http::read_body(response)
            .map(Answer::Body)
            .with_context(|| format!("response {url}")),
        Err(ureq::Error::Status(404, _)) => Ok(Answer::Missing),
        Err(ureq::Error::Status(code @ (403 | 429), _)) => Ok(Answer::Refused(code)),
        Err(ureq::Error::Status(code, _)) => Err(anyhow!("EasyEDA request failed: HTTP {code}")),
        Err(err) => Err(anyhow!("EasyEDA request failed: {err}")),
    }
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::sync::atomic::{AtomicUsize, Ordering};

    use super::*;
    use crate::unique::unique;

    fn client(fetch: Fetch) -> EasyedaClient {
        let dir = std::env::temp_dir().join(format!("pcbcraft-easyeda-{}", unique()));
        EasyedaClient {
            fetch,
            ..EasyedaClient::new(dir)
        }
    }

    fn drawing(url: &str) -> Vec<u8> {
        let own = json!({"success": true, "result": {"title": url}});
        own.to_string().into_bytes()
    }

    #[test]
    fn what_came_before_a_refusal_is_there_and_nothing_more_is_asked() {
        static ASKED: AtomicUsize = AtomicUsize::new(0);
        let mut own = client(|url| {
            ASKED.fetch_add(1, Ordering::Relaxed);
            Ok(match url {
                url if url.contains("C1/") => Answer::Body(drawing(url)),
                _ => Answer::Refused(403),
            })
        });
        assert!(matches!(own.component("C1"), Ok(CadDocument::Found(_))));
        for number in ["C2", "C3"] {
            let told = own.component(number).err().unwrap().to_string();
            assert!(told.contains("HTTP 403"), "{told}");
        }
        assert!(matches!(own.component("C1"), Ok(CadDocument::Found(_))));
        assert_eq!(ASKED.load(Ordering::Relaxed), 2, "C1 and C2, each once");

        // Some minutes later, in another process.
        own.refused = Mutex::default();
        own.fetch = |url| match url {
            url if url.contains("C1/") => bail!("asked again"),
            url => Ok(Answer::Body(drawing(url))),
        };
        for number in ["C1", "C2", "C3"] {
            assert!(matches!(own.component(number), Ok(CadDocument::Found(_))));
        }
        let _ = fs::remove_dir_all(&own.cache.dir);
    }

    #[test]
    fn a_failure_is_not_kept_but_a_number_without_a_drawing_is() {
        let mut own = client(|_| bail!("no network"));
        assert!(own.component("C1").is_err());
        own.fetch = |_| Ok(Answer::Missing);
        assert!(matches!(own.component("C1"), Ok(CadDocument::Missing)));
        own.fetch = |_| bail!("asked again");
        assert!(matches!(own.component("C1"), Ok(CadDocument::Missing)));
        let _ = fs::remove_dir_all(&own.cache.dir);
    }

    #[test]
    fn a_model_comes_from_the_cache_as_it_came_from_the_server() {
        let step = "ISO-10303-21;\nHEADER;\n";
        let mut own = client(|_| Ok(Answer::Body(b"ISO-10303-21;\nHEADER;\n".to_vec())));
        assert_eq!(own.step("one").unwrap().unwrap(), step.as_bytes());
        own.fetch = |_| Ok(Answer::Body(b"<html>not a model</html>".to_vec()));
        assert_eq!(own.step("one").unwrap().unwrap(), step.as_bytes());
        assert_eq!(own.step("two").unwrap(), None);
        assert_eq!(own.obj("two").unwrap(), None);
        let _ = fs::remove_dir_all(&own.cache.dir);
    }

    #[test]
    fn a_not_found_body_is_a_missing_component() {
        let body = br#"{"success":false,"code":404,"message":"Component not found"}"#;
        assert!(component(body).unwrap().is_null());
        let body = br#"{"success":false,"code":500,"message":"busy"}"#;
        assert_eq!(component(body).unwrap_err().to_string(), "busy");
    }

    #[test]
    fn an_obj_has_vertices() {
        assert!(!is_obj("<html></html>"));
        assert!(is_obj("v 0 0 0\nf 1 2 3\n"));
    }
}
