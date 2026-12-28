//! A netlist that somebody else wrote, checked before a simulator sees it.
//!
//! ngspice runs commands that it finds in a netlist, and some of them start
//! programs or read and write files. So this knows what may be in one, and
//! refuses the rest. ngspice gets a text made from the lines that passed, never
//! the text that was given: a comment such as `*#shell ls` is a command as well.

use thiserror::Error;

/// Longer than any circuit that somebody writes for one question.
const MOST_BYTES: usize = 1 << 20;
/// Reasons listed at most.
const MOST_REASONS: usize = 10;

/// Words with a dot that only describe the circuit.
const DESCRIBING: &[&str] = &[
    ".model", ".subckt", ".ends", ".macro", ".eom", ".param", ".params", ".func", ".global", ".ic",
    ".nodeset", ".temp", ".option", ".options", ".opt", ".save", ".if", ".elseif", ".else",
    ".endif",
];

const ANALYSES: &[&str] = &[
    ".op", ".dc", ".ac", ".tran", ".noise", ".tf", ".sens", ".pz", ".disto",
];

/// Words that ask for a report in the log. The result file has the numbers.
const REPORTING: &[&str] = &[
    ".print", ".plot", ".meas", ".measure", ".four", ".fourier", ".probe", ".width", ".title",
];

/// The first letters of elements. Not `A`: a code model can start a program and
/// open files. Not `N`: it stands for a model from a compiled file.
const ELEMENTS: &str = "bcdefghijklmopqrstuvwxyz";

const MODELS: &[&str] = &[
    "r", "res", "c", "cap", "l", "ind", "d", "npn", "pnp", "njf", "pjf", "nmos", "pmos", "nmf",
    "pmf", "nhfet", "phfet", "vdmos", "vdmosn", "vdmosp", "nsoi", "psoi", "sw", "csw", "urc",
    "ltra", "txl", "cpl", "mesa", "hfet",
];

/// ngspice turns an option into a variable, and some variables name files or
/// programs. These only steer the calculation.
const OPTIONS: &[&str] = &[
    "abstol",
    "acct",
    "altinit",
    "autostop",
    "bypass",
    "chgtol",
    "convabsstep",
    "convstep",
    "cshunt",
    "defad",
    "defas",
    "defl",
    "defw",
    "gmin",
    "gminsteps",
    "interp",
    "itl1",
    "itl2",
    "itl3",
    "itl4",
    "itl5",
    "itl6",
    "keepopinfo",
    "klu",
    "list",
    "maxord",
    "method",
    "minbreak",
    "noinit",
    "nomod",
    "noopac",
    "noopiter",
    "nopage",
    "pivrel",
    "pivtol",
    "ramptime",
    "reltol",
    "rshunt",
    "savecurrents",
    "scale",
    "seed",
    "sparse",
    "srcsteps",
    "temp",
    "tnom",
    "trtol",
    "trytocompact",
    "vntol",
    "warn",
    "xmu",
];

#[derive(Debug, Error, Clone, PartialEq, Eq)]
#[error("the netlist is refused, and nothing was run:\n{}", .0.join("\n"))]
pub struct Refused(pub Vec<String>);

/// A netlist that starts no program and opens no file. Only [`RawNetlist::read`]
/// makes one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RawNetlist {
    text: String,
    left_out: Vec<String>,
}

/// A line with the lines that continue it.
struct Line {
    number: usize,
    text: String,
}

impl RawNetlist {
    /// Every line counts, also the first one: there is no line for a title.
    pub fn read(text: &str) -> Result<Self, Refused> {
        if text.len() > MOST_BYTES {
            let most = MOST_BYTES >> 10;
            return Err(Refused(vec![format!("it is longer than {most} KiB")]));
        }
        let mut reasons = Vec::new();
        let lines = lines_of(text, &mut reasons);
        // The first line is the title for ngspice, and `*ng_script` there would
        // turn the whole file into commands.
        let mut own = String::from("* pcbcraft\n");
        let mut left_out = Vec::new();
        let mut has_analysis = false;
        let mut has_ended = false;
        for line in &lines {
            let refused = if has_ended {
                Err("it is after .end; ngspice runs commands that it finds there".into())
            } else {
                check(&line.text)
            };
            match refused {
                Err(reason) => reasons.push(because(line.number, &line.text, &reason)),
                Ok(Use::Leave) => left_out.push(line.text.clone()),
                Ok(Use::End) => has_ended = true,
                Ok(used) => {
                    has_analysis |= used == Use::Analysis;
                    own += &line.text;
                    own.push('\n');
                }
            }
        }
        if reasons.is_empty() && !has_analysis {
            reasons.push(format!("it asks for nothing; add {}", ANALYSES.join(", ")));
        }
        if !reasons.is_empty() {
            let more = reasons.len().saturating_sub(MOST_REASONS);
            reasons.truncate(MOST_REASONS);
            if more > 0 {
                reasons.push(format!("and {more} more"));
            }
            return Err(Refused(reasons));
        }
        own += ".end\n";
        Ok(Self {
            text: own,
            left_out,
        })
    }

    /// What the simulator gets.
    pub fn text(&self) -> &str {
        &self.text
    }

    /// Lines that ask for a printed report, which nobody would see.
    pub fn left_out(&self) -> &[String] {
        &self.left_out
    }
}

fn because(number: usize, text: &str, reason: &str) -> String {
    const SHOWN: usize = 60;
    let mut shown: String = text.chars().take(SHOWN).collect();
    if shown.len() < text.len() {
        shown.push('…');
    }
    format!("line {number}, `{shown}`: {reason}")
}

/// The lines without comments, each joined with those that continue it.
fn lines_of(text: &str, reasons: &mut Vec<String>) -> Vec<Line> {
    let mut lines: Vec<Line> = Vec::new();
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    for (index, line) in text.split('\n').enumerate() {
        let number = index + 1;
        let line = line.strip_suffix('\r').unwrap_or(line);
        let line = without_comment(line).trim();
        if line.is_empty() {
            continue;
        }
        let line = line.replace(['\u{b5}', '\u{3bc}'], "u").replace('\t', " ");
        if let Some(sign) = line.chars().find(|sign| !is_plain(*sign)) {
            let reason = format!("{sign:?} cannot be in a netlist; {}", instead_of(sign));
            let shown: String = line.chars().filter(|sign| !sign.is_control()).collect();
            reasons.push(because(number, &shown, &reason));
            continue;
        }
        match (line.strip_prefix('+'), lines.last_mut()) {
            (Some(more), Some(last)) => {
                last.text.push(' ');
                last.text += more.trim();
            }
            (Some(_), None) => reasons.push(because(number, &line, "it continues no line")),
            (None, _) => lines.push(Line { number, text: line }),
        }
    }
    lines
}

fn without_comment(line: &str) -> &str {
    let line = line.trim();
    if line.starts_with(['*', '$']) {
        return "";
    }
    let after_space = |at: usize| line[..at].ends_with(char::is_whitespace);
    let dollar = line.match_indices('$').map(|(at, _)| at).find(|at| {
        after_space(*at) && !line[at + 1..].starts_with(|own: char| !own.is_whitespace())
    });
    let ends = [line.find(';'), line.find("//"), dollar];
    &line[..ends.into_iter().flatten().min().unwrap_or(line.len())]
}

fn is_plain(sign: char) -> bool {
    (' '..='~').contains(&sign) && !matches!(sign, '`' | '"' | '\\')
}

fn instead_of(sign: char) -> &'static str {
    match sign {
        '`' => "ngspice runs what is between two of them",
        '"' => "it is for names of files; put an expression into ' ' or { }",
        '\\' => "continue a line with + at the start of the next",
        '\u{3a9}' | '\u{2126}' => "a resistance needs no unit",
        _ => "take plain letters",
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Use {
    Keep,
    Analysis,
    Leave,
    End,
}

fn check(line: &str) -> Result<Use, String> {
    let lower = line.to_ascii_lowercase();
    let word = lower.split(' ').next().unwrap_or_default();
    let used = if word.starts_with('.') {
        dotted(word, &lower)?
    } else {
        element(word)?;
        Use::Keep
    };
    if used != Use::Leave && names_a_file(&lower) {
        return Err("it opens a file; write the numbers into the netlist".into());
    }
    Ok(used)
}

fn element(word: &str) -> Result<(), String> {
    match word.chars().next() {
        Some(letter) if ELEMENTS.contains(letter) => Ok(()),
        Some('a') => Err("an element A is a code model, and those can start programs and open files; take a B source, or E, G, and S".into()),
        Some('n') => Err("an element N needs a compiled model from a file".into()),
        _ => Err("it is no element; a title is a comment and starts with *".into()),
    }
}

fn dotted(word: &str, line: &str) -> Result<Use, String> {
    if word == ".end" {
        return Ok(Use::End);
    }
    if ANALYSES.contains(&word) {
        return Ok(Use::Analysis);
    }
    if REPORTING.contains(&word) {
        return Ok(Use::Leave);
    }
    match word {
        ".model" => model(line)?,
        ".option" | ".options" | ".opt" => options(line)?,
        word if DESCRIBING.contains(&word) => {}
        ".control" | ".endc" | ".exec" => {
            return Err("commands are not allowed, because they can start programs and write files; ask with .op, .dc, .ac, .tran, .noise, or .tf".into())
        }
        ".include" | ".inc" | ".incl" | ".lib" | ".endl" => {
            return Err("it reads another file, which can hold commands; paste the .model or .subckt that you need".into())
        }
        ".step" => {
            return Err("ngspice has no .step; call spice_run in a loop of a script".into())
        }
        _ => {
            return Err(format!(
                "{word} is not allowed; allowed are {}, {}, and .end",
                ANALYSES.join(", "),
                DESCRIBING.join(", ")
            ))
        }
    }
    Ok(Use::Keep)
}

/// Splits where ngspice may split, so that both see the same words.
fn words(line: &str) -> impl Iterator<Item = &str> {
    let parts = line.split([' ', '(', ')', ',', '=']);
    parts.filter(|word| !word.is_empty())
}

fn model(line: &str) -> Result<(), String> {
    match words(line).nth(2) {
        Some(kind) if MODELS.contains(&kind) => Ok(()),
        Some(kind) => Err(format!(
            "a model of the type {kind} is not allowed; allowed are {}",
            MODELS.join(", ")
        )),
        None => Err("it needs a name and a type, as in .model D1 D(IS=1n)".into()),
    }
}

fn options(line: &str) -> Result<(), String> {
    let line = line.replace(" =", "=").replace("= ", "=");
    for option in line.split([' ', ',']).skip(1).filter(|own| !own.is_empty()) {
        let (name, value) = option.split_once('=').unwrap_or((option, ""));
        let is_value = |sign: char| sign.is_ascii_alphanumeric() || "+-._".contains(sign);
        if !OPTIONS.contains(&name) {
            return Err(format!(
                "the option {name} is not allowed; allowed are {}",
                OPTIONS.join(", ")
            ));
        }
        if !value.chars().all(is_value) {
            return Err(format!("the option {name} needs a plain value"));
        }
    }
    Ok(())
}

/// `file=x`, `process_file = x`, and what else ends in the same word.
fn names_a_file(line: &str) -> bool {
    line.match_indices("file")
        .any(|(at, word)| line[at + word.len()..].trim_start().starts_with('='))
}

#[cfg(test)]
mod tests {
    use super::*;

    const DIVIDER: &str = "V1 in 0 10\nR1 in out 1k\nR2 out 0 1k\n";

    fn refused(text: &str) -> String {
        RawNetlist::read(text).unwrap_err().to_string()
    }

    #[test]
    fn a_circuit_passes_without_its_comments() {
        let given = "* a title\n\
             .param r = {2*500} ; half\r\n\
             V1 in 0\n+ DC 10 $ supply\n\
             * between\n\
             +\tAC 1 // small\n\
             R1 in out {r}\n\
             C1 out 0 1µ\n\
             Q1 out in 0 BC\n\
             .model BC NPN (IS=1e-14\n+ BF=200)\n\
             .options savecurrents reltol = 1e-4, method=gear\n\
             .print tran v(out)\n\
             .tran 1u 1m\n\
             .END\n\n* bye\n";
        let own = RawNetlist::read(given).unwrap();
        assert_eq!(
            own.text(),
            "* pcbcraft\n\
             .param r = {2*500}\n\
             V1 in 0 DC 10 AC 1\n\
             R1 in out {r}\n\
             C1 out 0 1u\n\
             Q1 out in 0 BC\n\
             .model BC NPN (IS=1e-14 BF=200)\n\
             .options savecurrents reltol = 1e-4, method=gear\n\
             .tran 1u 1m\n\
             .end\n"
        );
        assert_eq!(own.left_out(), [".print tran v(out)"]);
    }

    #[test]
    fn whatever_starts_a_program_is_refused() {
        for (more, wanted) in [
            (".control\nshell ls\n.endc", "line 4, `.control`: commands"),
            ("  .CONTROL\nshell ls\n.ENDC", "commands are not allowed"),
            (".control\n!ls\n.endc", "commands are not allowed"),
            (".con\n+trol", ".con is not allowed"),
            (".op\n.end\n.control\nshell ls\n.endc", "after .end"),
            (".exec ls", "commands"),
            (".include models.lib", "another file"),
            (".inc 'models.lib'", "another file"),
            (".LIB models.lib tt", "another file"),
            (".csparam x=1", ".csparam is not allowed"),
            ("Apr [a] c null [o] pr", "code model"),
            (".model pr d_process(x=1)", "type d_process"),
            (".model pr,d_process d(x=1)", "type d_process"),
            (".model pr filesource (x=1)", "type filesource"),
            (".param x=`ls`", "ngspice runs"),
            (".param x=\"ls\"", "names of files"),
            ("shell ls", ""),
            ("N1 a b m", "compiled model"),
            ("!ls", "no element"),
            ("R3 a 0 1k \\\\\n.op", "continue a line"),
            ("R3 a 0 1k\r.control", "cannot be in a netlist"),
            ("R3 a 0 1k\u{b}.control", "cannot be in a netlist"),
            (".options rawfile=x", "the option rawfile"),
            (".options temp=1(editor=x", "plain value"),
            ("V3 a 0 PWL file=x.txt", "opens a file"),
            (".model m nmos(level=1 some_file = x)", "opens a file"),
        ] {
            let given = format!("{DIVIDER}{more}\n");
            let err = refused(&given);
            assert!(err.contains(wanted), "{more}: {err}");
        }
    }

    #[test]
    fn commands_in_comments_do_not_reach_the_simulator() {
        for hidden in [
            "*ng_script",
            "*#shell touch hit",
            "  *# shell touch hit",
            "R3 out 0 1k ; *#shell touch hit",
            "R3 out 0 1k $ *#shell touch hit",
        ] {
            let own = RawNetlist::read(&format!("{hidden}\n{DIVIDER}.op\n{hidden}")).unwrap();
            let comments = own.text().matches('*').count();
            assert_eq!(comments, 1, "{}", own.text());
            assert!(!own.text().contains("hit"), "{}", own.text());
        }
    }

    #[test]
    fn a_netlist_that_is_none_says_what_it_needs() {
        assert!(refused(DIVIDER).contains("add .op"));
        assert!(refused("").contains("add .op"));
        assert!(refused("+ 1k\n.op").contains("continues no line"));
        assert!(refused("Ω\n.op").contains("needs no unit"));
        assert!(refused(".step param r 1 2 1\n.op").contains("loop"));
        let many = ".control\n".repeat(30);
        assert!(refused(&many).ends_with("and 20 more"));
        assert!(refused(&"* x\n".repeat(MOST_BYTES)).contains("longer"));
    }
}
