//! Go's `flag.FlagSet` as `Main` uses it: string and bool flags, `ContinueOnError`, its
//! output the writer `Main` is given. `-flag` or `--flag`, a value after `=` or as the next
//! argument (a bool takes only `=`); `-h` and `-help` print the usage and fail with
//! "flag: help requested"; a flag it doesn't know, bad syntax, a missing value or a bad
//! bool prints the error and the usage and fails with that error; the first argument that
//! isn't a flag, or `--`, ends the flags.

use std::collections::BTreeMap;
use std::io::Write;

use crate::gostr::quote;

/// A flag's value.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Value {
    Str(String),
    Bool(bool),
}

struct Flag {
    usage: &'static str,
    default: Value,
    value: Value,
}

/// Go's `flag.FlagSet` named for its usage line.
pub(crate) struct FlagSet {
    name: &'static str,
    formal: BTreeMap<&'static str, Flag>,
    args: Vec<String>,
}

impl FlagSet {
    pub(crate) fn new(name: &'static str) -> FlagSet {
        FlagSet {
            name,
            formal: BTreeMap::new(),
            args: Vec::new(),
        }
    }

    /// Go's `StringVar`.
    pub(crate) fn string(&mut self, name: &'static str, default: String, usage: &'static str) {
        let v = Value::Str(default);
        self.formal.insert(
            name,
            Flag {
                usage,
                default: v.clone(),
                value: v,
            },
        );
    }

    /// Go's `BoolVar`.
    pub(crate) fn bool(&mut self, name: &'static str, default: bool, usage: &'static str) {
        let v = Value::Bool(default);
        self.formal.insert(
            name,
            Flag {
                usage,
                default: v.clone(),
                value: v,
            },
        );
    }

    pub(crate) fn get_string(&self, name: &str) -> String {
        match &self.formal[name].value {
            Value::Str(s) => s.clone(),
            Value::Bool(b) => b.to_string(),
        }
    }

    pub(crate) fn get_bool(&self, name: &str) -> bool {
        matches!(self.formal[name].value, Value::Bool(true))
    }

    /// Go's `NArg`: the arguments left after the flags.
    pub(crate) fn narg(&self) -> usize {
        self.args.len()
    }

    /// Go's `PrintDefaults` under its usage line, as the default `Usage` prints them.
    fn usage(&self, w: &mut dyn Write) {
        let mut out = format!("Usage of {}:\n", self.name);
        for (name, f) in &self.formal {
            let mut b = format!("  -{name}");
            if let Value::Str(_) = f.default {
                b.push_str(" string");
            }
            if b.len() <= 4 {
                b.push('\t');
            } else {
                b.push_str("\n    \t");
            }
            b.push_str(&f.usage.replace('\n', "\n    \t"));
            match &f.default {
                Value::Str(s) if !s.is_empty() => b.push_str(&format!(" (default {})", quote(s))),
                Value::Bool(true) => b.push_str(" (default true)"),
                _ => {}
            }
            out.push_str(&b);
            out.push('\n');
        }
        let _ = w.write_all(out.as_bytes());
    }

    /// Go's `failf`: the error printed, then the usage.
    fn fail(&self, msg: String, w: &mut dyn Write) -> String {
        let _ = writeln!(w, "{msg}");
        self.usage(w);
        msg
    }

    /// Go's `Parse` under `ContinueOnError`; the error is Go's text.
    pub(crate) fn parse(&mut self, args: &[String], w: &mut dyn Write) -> Result<(), String> {
        self.args = args.to_vec();
        while self.parse_one(w)? {}
        Ok(())
    }

    fn parse_one(&mut self, w: &mut dyn Write) -> Result<bool, String> {
        let Some(s) = self.args.first().cloned() else {
            return Ok(false);
        };
        let b = s.as_bytes();
        if b.len() < 2 || b[0] != b'-' {
            return Ok(false);
        }
        let mut minuses = 1;
        if b[1] == b'-' {
            minuses += 1;
            if b.len() == 2 {
                self.args.remove(0);
                return Ok(false);
            }
        }
        let mut name = &s[minuses..];
        if name.is_empty() || name.starts_with('-') || name.starts_with('=') {
            return Err(self.fail(format!("bad flag syntax: {s}"), w));
        }
        self.args.remove(0);
        let mut value = None;
        // An `=` after the first byte splits the value off.
        if let Some(i) = name.as_bytes()[1..].iter().position(|&c| c == b'=') {
            value = Some(name[i + 2..].to_string());
            name = &name[..i + 1];
        }
        let Some(flag) = self.formal.get(name) else {
            if name == "help" || name == "h" {
                self.usage(w);
                return Err("flag: help requested".to_string());
            }
            return Err(self.fail(format!("flag provided but not defined: -{name}"), w));
        };
        let new = match flag.default {
            Value::Bool(_) => match value.as_deref().map(parse_bool).unwrap_or(Some(true)) {
                Some(v) => Value::Bool(v),
                None => {
                    let msg = format!(
                        "invalid boolean value {} for -{name}: parse error",
                        quote(value.as_deref().unwrap_or(""))
                    );
                    return Err(self.fail(msg, w));
                }
            },
            Value::Str(_) => {
                if value.is_none() && !self.args.is_empty() {
                    value = Some(self.args.remove(0));
                }
                match value {
                    Some(v) => Value::Str(v),
                    None => {
                        return Err(self.fail(format!("flag needs an argument: -{name}"), w));
                    }
                }
            }
        };
        let name = name.to_string();
        self.formal.get_mut(name.as_str()).unwrap().value = new;
        Ok(true)
    }
}

/// Go's `strconv.ParseBool`.
fn parse_bool(s: &str) -> Option<bool> {
    match s {
        "1" | "t" | "T" | "TRUE" | "true" | "True" => Some(true),
        "0" | "f" | "F" | "FALSE" | "false" | "False" => Some(false),
        _ => None,
    }
}
