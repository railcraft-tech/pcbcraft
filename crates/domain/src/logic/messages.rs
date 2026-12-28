//! What GHDL prints. It ends with 0 also when an assertion failed, so the text
//! decides.

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Severity {
    Note,
    Warning,
    Error,
    Failure,
}

impl Severity {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Note => "note",
            Self::Warning => "warning",
            Self::Error => "error",
            Self::Failure => "failure",
        }
    }

    fn parse(text: &str) -> Option<Self> {
        let all = [Self::Note, Self::Warning, Self::Error, Self::Failure];
        all.into_iter().find(|own| own.as_str() == text)
    }
}

/// An assertion or a report of the source.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Message {
    pub file: String,
    pub line: u32,
    /// As GHDL writes it, for example `49320ns`.
    pub at: String,
    pub severity: Severity,
    pub text: String,
}

/// How a run ended.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Ending {
    /// The source called `std.env.finish` or `std.env.stop`.
    Finished { at: String },
    /// It reached the time at which it was to be stopped.
    Stopped { at: String },
    /// Signals went on to change without any time passing.
    Unsettled { at: String },
    /// Nothing was left to happen.
    Idle,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Said {
    pub messages: Vec<Message>,
    pub ending: Ending,
    /// What it says about itself: mistakes in the source, and a run that broke.
    pub others: Vec<String>,
}

impl Said {
    pub fn read(log: &str) -> Self {
        let mut own = Self {
            messages: Vec::new(),
            ending: Ending::Idle,
            others: Vec::new(),
        };
        // The text of a report can go on in the next line.
        let mut goes_on = false;
        for line in log.lines() {
            if let Some(ending) = ending(line) {
                own.ending = ending;
                goes_on = false;
            } else if let Some(message) = message(line) {
                own.messages.push(message);
                goes_on = true;
            } else if goes_on && !line.contains("ghdl:") {
                let last = own.messages.last_mut().expect("it goes on");
                last.text.push('\n');
                last.text.push_str(line);
            } else if !line.trim().is_empty() {
                own.others.push(line.trim_end().to_string());
                goes_on = false;
            }
        }
        own
    }
}

fn ending(line: &str) -> Option<Ending> {
    let at = |text: &str| {
        let time = text.split_once('@').map_or("", |(_, time)| time);
        time.split_whitespace().next().unwrap_or("").to_string()
    };
    if line.starts_with("simulation finished @") || line.starts_with("simulation stopped @") {
        return Some(Ending::Finished { at: at(line) });
    }
    let info = line.split_once(":info: simulation stopped ")?.1;
    Some(if info.contains("--stop-delta") {
        Ending::Unsettled { at: at(info) }
    } else {
        Ending::Stopped { at: at(info) }
    })
}

/// `test.vhd:22:25:@16500ns:(report error): the text`
fn message(line: &str) -> Option<Message> {
    let (place, rest) = line.split_once(":@")?;
    let (at, rest) = rest.split_once(":(")?;
    let (kind, text) = rest.split_once("): ").or_else(|| {
        let kind = rest.strip_suffix("):")?;
        Some((kind, ""))
    })?;
    let severity = kind
        .strip_prefix("report ")
        .or_else(|| kind.strip_prefix("assertion "))?;
    // On Windows the path has a colon of its own.
    let mut place = place.rsplitn(3, ':');
    let (_, number, file) = (place.next()?, place.next()?, place.next()?);
    Some(Message {
        file: file.to_string(),
        line: number.parse().ok()?,
        at: at.to_string(),
        severity: Severity::parse(severity)?,
        text: text.to_string(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn assertions_reports_and_the_end_are_read() {
        let own = Said::read(
            "C:\\x\\test.vhd:22:25:@16500ns:(report error): address 120: MATCHL is 1\n\
             test.vhd:27:7:@47380ns:(assertion warning): two\nlines\n\
             test.vhd:36:5:@49320ns:(report note): \n\
             simulation finished @49320ns\n",
        );
        assert_eq!(own.others, Vec::<String>::new());
        assert_eq!(own.messages.len(), 3);
        let first = &own.messages[0];
        assert_eq!((first.file.as_str(), first.line), ("C:\\x\\test.vhd", 22));
        assert_eq!(
            (first.at.as_str(), first.severity),
            ("16500ns", Severity::Error)
        );
        assert_eq!(first.text, "address 120: MATCHL is 1");
        assert_eq!(own.messages[1].text, "two\nlines");
        assert_eq!(
            own.ending,
            Ending::Finished {
                at: "49320ns".into()
            }
        );
    }

    #[test]
    fn each_other_end_is_told_apart() {
        let of = |log: &str| Said::read(log).ending;
        assert_eq!(
            of("ghdl:info: simulation stopped by --stop-time @1us\n"),
            Ending::Stopped { at: "1us".into() }
        );
        assert_eq!(
            of("/opt/bin/ghdl:info: simulation stopped @0ms by --stop-delta=5000\n"),
            Ending::Unsettled { at: "0ms".into() }
        );
        assert_eq!(of(""), Ending::Idle);
    }

    #[test]
    fn a_run_that_broke_says_why() {
        let own = Said::read(
            "g.vhd:4:31:@5ns:(assertion error): low\n\
             ghdl:error: bound check failure at g.vhd:4\n  instance: /g/P0\n\
             k.vhd:7:67:error: no architecture in library for entity \"leaf\"\n",
        );
        assert_eq!(own.messages[0].text, "low");
        assert_eq!(own.others.len(), 3);
        assert!(own.others[2].contains("no architecture"));
    }
}
