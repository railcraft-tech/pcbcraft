//! Answers of the server that are kept for some days.

use std::collections::hash_map::DefaultHasher;
use std::fs;
use std::hash::{Hash, Hasher};
use std::path::PathBuf;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use anyhow::Result;
use serde_json::{json, Value};

const DAY: Duration = Duration::from_secs(24 * 60 * 60);
/// Stackups and tables.
pub const TABLES: Duration = Duration::from_secs(7 * DAY.as_secs());
/// The impedance of one cross-section.
pub const CALCULATIONS: Duration = Duration::from_secs(30 * DAY.as_secs());

pub struct Cache {
    pub dir: PathBuf,
    /// Ask again, whatever is there.
    pub refresh: bool,
}

/// An answer, and when the server gave it.
pub struct Kept {
    pub answer: Value,
    pub asked: SystemTime,
}

impl Cache {
    /// The question is in the file as well, so a wrong hash is noticed.
    fn path(&self, question: &Value) -> PathBuf {
        let mut hasher = DefaultHasher::new();
        question.to_string().hash(&mut hasher);
        self.dir.join(format!("{:016x}.json", hasher.finish()))
    }

    pub fn get(&self, question: &Value, age: Duration) -> Option<Kept> {
        if self.refresh {
            return None;
        }
        let text = fs::read_to_string(self.path(question)).ok()?;
        let mut own: Value = serde_json::from_str(&text).ok()?;
        let asked = UNIX_EPOCH + Duration::from_secs(own["asked"].as_u64()?);
        // A file from the future comes from a clock that was wrong.
        let is_fresh = asked.elapsed().is_ok_and(|own| own < age);
        (is_fresh && own["question"] == *question).then(|| Kept {
            answer: own["answer"].take(),
            asked,
        })
    }

    /// A cache that cannot be written only costs time.
    pub fn put(&self, question: &Value, answer: &Value) {
        let now = SystemTime::now().duration_since(UNIX_EPOCH);
        let own = json!({
            "asked": now.map_or(0, |own| own.as_secs()),
            "question": question,
            "answer": answer,
        });
        let path = self.path(question);
        let temp = path.with_extension(format!("{}.tmp", super::unique()));
        let written = fs::create_dir_all(&self.dir)
            .and_then(|()| fs::write(&temp, own.to_string()))
            .and_then(|()| fs::rename(&temp, &path));
        if written.is_err() {
            let _ = fs::remove_file(&temp);
        }
    }

    /// From the cache, or from the server, which must have an answer to keep.
    pub fn or_ask(
        &self,
        question: &Value,
        age: Duration,
        ask: impl FnOnce() -> Result<Value>,
    ) -> Result<Kept> {
        if let Some(kept) = self.get(question, age) {
            return Ok(kept);
        }
        let answer = ask()?;
        self.put(question, &answer);
        Ok(Kept {
            answer,
            asked: SystemTime::now(),
        })
    }
}

#[cfg(test)]
mod tests {
    use anyhow::bail;

    use super::*;

    #[test]
    fn an_answer_is_kept_until_it_is_old_or_asked_for_again() {
        let dir = std::env::temp_dir().join(format!("pcbcraft-cache-{}", super::super::unique()));
        let mut own = Cache {
            dir: dir.clone(),
            refresh: false,
        };
        let question = json!({"layers": 4});
        let fails = own.or_ask(&question, DAY, || bail!("no network"));
        assert!(fails.is_err(), "a failure is not kept");
        own.or_ask(&question, DAY, || Ok(json!(1))).unwrap();
        let again = |own: &Cache, age| own.or_ask(&question, age, || Ok(json!(2))).unwrap().answer;
        assert_eq!(again(&own, DAY), 1);
        assert_eq!(again(&own, Duration::ZERO), 2);
        own.refresh = true;
        own.or_ask(&question, DAY, || Ok(json!(3))).unwrap();
        own.refresh = false;
        assert_eq!(again(&own, DAY), 3);
        let other = own.get(&json!({"layers": 6}), DAY);
        assert!(other.is_none());
        let _ = fs::remove_dir_all(dir);
    }
}
