//! `machinekit diff`: exit 0 for equal states, 1 for differences, 2 for a usage error or a file that cannot be read
//! or decoded.

use std::ffi::OsString;
use std::fmt::Write as _;
use std::io::{self, Write};
use std::path::Path;

use machinekit_core::Limits;
use machinekit_model::codec::MachineState;
use machinekit_model::diff::{Difference, Value, diff_bounded};

use crate::read_bounded;

/// `text` as a JSON string, quotes included.
pub(crate) fn json_string(text: &str) -> String {
    let mut out = String::from("\"");
    for c in text.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if c < ' ' => {
                let _ = write!(out, "\\u{:04x}", u32::from(c));
            }
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

/// Numbers are hexadecimal strings: a JSON number loses bits above 2^53 in many readers.
fn json_value(value: Option<Value>) -> String {
    match value {
        None => "null".into(),
        Some(Value::Uint(v)) => format!("\"0x{v:X}\""),
        Some(Value::Bool(v)) => v.to_string(),
        Some(Value::Opaque { len, fnv1a64 }) => {
            format!("{{\"length\":{len},\"fnv1a64\":\"{fnv1a64:016x}\"}}")
        }
    }
}

fn print_json(out: &mut impl Write, files: [&Path; 2], found: &[Difference]) -> io::Result<()> {
    let [a, b] = files.map(|f| json_string(&f.to_string_lossy()));
    write!(out, "{{\"a\":{a},\"b\":{b},\"differences\":[")?;
    for (i, d) in found.iter().enumerate() {
        let comma = if i == 0 { "" } else { "," };
        write!(
            out,
            "{comma}{{\"path\":{},\"a\":{},\"b\":{}}}",
            json_string(&d.path),
            json_value(d.a),
            json_value(d.b)
        )?;
    }
    writeln!(out, "]}}")
}

fn print_text(out: &mut impl Write, found: &[Difference]) -> io::Result<()> {
    let text = |v: Option<Value>| v.map_or_else(|| "absent".into(), |v| v.to_string());
    for d in found {
        writeln!(out, "{}: {} -> {}", d.path, text(d.a), text(d.b))?;
    }
    Ok(())
}

fn load(path: &Path, limits: &Limits) -> Option<MachineState> {
    let report = |error: &dyn std::fmt::Display| {
        eprintln!("machinekit: {}: {error}", path.display());
    };
    let bytes = read_bounded(path, limits).map_err(|e| report(&e)).ok()?;
    MachineState::from_bytes(&bytes, limits)
        .map_err(|e| report(&e))
        .ok()
}

/// Runs the command on the arguments after `diff`; `None` for a usage error.
pub fn run(args: &[OsString]) -> Option<u8> {
    let (mut json, mut all, mut files) = (false, false, Vec::new());
    for arg in args {
        match arg.to_str() {
            Some("--json") => json = true,
            Some("--all") => all = true,
            Some(flag) if flag.starts_with("--") => return None,
            _ => files.push(Path::new(arg)),
        }
    }
    let [a, b] = files[..] else { return None };

    let limits = Limits::default();
    let (Some(left), Some(right)) = (load(a, &limits), load(b, &limits)) else {
        return Some(2);
    };
    let found = match diff_bounded(&left, &right, all, &limits) {
        Ok(found) => found,
        Err(error) => {
            eprintln!("machinekit: cannot compare: {error}");
            return Some(2);
        }
    };
    let mut out = io::BufWriter::new(io::stdout().lock());
    let written = if json {
        print_json(&mut out, [a, b], &found)
    } else {
        print_text(&mut out, &found)
    };
    Some(match written.and_then(|()| out.flush()) {
        Ok(()) => u8::from(!found.is_empty()),
        Err(error) => {
            eprintln!("machinekit: cannot write output: {error}");
            2
        }
    })
}

#[cfg(test)]
mod tests {
    use super::json_string;

    #[test]
    fn strings_are_escaped() {
        assert_eq!(
            json_string("a\"b\\c\nd\re\tf\u{1}g\u{1f}é"),
            "\"a\\\"b\\\\c\\nd\\re\\tf\\u0001g\\u001fé\""
        );
    }
}
