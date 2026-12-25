//! `machinekit validate`: every finding of the model validator over an `mkstate` file and, with `--target`, of the
//! compatibility matrix over profiles the caller supplies. Exit 0 with no blocker, 1 with one or more, 2 for a usage
//! error or a file that cannot be read or decoded.
//!
//! What could not be checked is reported as `unknown`, which does not change the exit status; a compatibility fact
//! that no profile supplies is a blocker.

use std::ffi::OsString;
use std::io::{self, Write};
use std::path::Path;

use machinekit_core::{Error, Limits};
use machinekit_model::codec::{MachineState, VpState};
use machinekit_model::compat::{self, MATRIX, SourceProfile};
use machinekit_model::lapic::offset;
use machinekit_model::msr::MsrSet;
use machinekit_model::profile;
use machinekit_model::validate::{Apic, Input, Severity, x64};

use crate::diff::json_string;
use crate::read_bounded;

const BLOCKER: &str = "blocker";
const WARNING: &str = "warning";
const UNKNOWN: &str = "unknown";

struct Finding {
    severity: &'static str,
    check: String,
    vp: Option<u32>,
    detail: String,
}

struct Report {
    findings: Vec<Finding>,
    max: u64,
}

impl Report {
    fn add(
        &mut self,
        severity: &'static str,
        check: impl Into<String>,
        vp: Option<u32>,
        detail: impl Into<String>,
    ) -> Result<(), Error> {
        let count = self.findings.len() as u64 + 1;
        if count > self.max {
            return Err(Error::Limit {
                limit: "max_count",
                value: count,
                max: self.max,
            });
        }
        self.findings.push(Finding {
            severity,
            check: check.into(),
            vp,
            detail: detail.into(),
        });
        Ok(())
    }

    fn count(&self, severity: &str) -> usize {
        self.findings
            .iter()
            .filter(|f| f.severity == severity)
            .count()
    }
}

fn processor(vp: &VpState, report: &mut Report) -> Result<(), Error> {
    let index = Some(vp.index);
    let Some(registers) = &vp.registers else {
        return report.add(
            BLOCKER,
            "Registers",
            index,
            "no register file: the processor cannot be checked",
        );
    };
    let none = MsrSet::new();
    if vp.msrs.is_none() {
        report.add(UNKNOWN, "Msrs", index, "no MSRs: MSR checks did not run")?;
    }
    let mut input = Input::new(registers, vp.msrs.as_ref().unwrap_or(&none));
    input.apic = vp.lapic.as_ref().and_then(|page| {
        Some(Apic {
            svr: page.reg(offset::SVR)?,
            tpr: page.reg(offset::TPR)?,
        })
    });
    if input.apic.is_none() {
        report.add(
            UNKNOWN,
            "Apic",
            index,
            "no APIC page: APIC page checks did not run",
        )?;
    }
    if vp.xsave.is_some() {
        report.add(
            UNKNOWN,
            "Xsave",
            index,
            "the XSAVE area was not checked: that needs CPUID data",
        )?;
    }
    for blob in &vp.blobs {
        report.add(
            UNKNOWN,
            "Blob",
            index,
            format!("state blob of kind {} is not decoded", blob.kind),
        )?;
    }
    for found in x64(&input) {
        let severity = match found.severity {
            Severity::Error => BLOCKER,
            Severity::Warning => WARNING,
        };
        report.add(severity, format!("{:?}", found.rule), index, found.detail)?;
    }
    Ok(())
}

fn state_checks(state: &MachineState, report: &mut Report) -> Result<(), Error> {
    if state.vps.is_empty() {
        report.add(BLOCKER, "Registers", None, "no virtual processor state")?;
    }
    report.add(
        UNKNOWN,
        "MemoryMap",
        None,
        "no memory map is decoded: page-table roots were not checked against RAM",
    )?;
    report.add(
        UNKNOWN,
        "AddressWidths",
        None,
        "the processor's address widths are not known: the architectural maxima were assumed",
    )?;
    for section in &state.sections {
        report.add(
            UNKNOWN,
            "Section",
            None,
            format!("section {} is not decoded or checked", section.id),
        )?;
    }
    for vp in &state.vps {
        processor(vp, report)?;
    }
    Ok(())
}

#[derive(Default)]
struct Args<'a> {
    json: bool,
    file: Option<&'a Path>,
    source: Option<&'a Path>,
    target: Option<&'a Path>,
}

fn parse_args(args: &[OsString]) -> Option<Args<'_>> {
    let mut out = Args::default();
    let mut args = args.iter();
    while let Some(arg) = args.next() {
        let slot = match arg.to_str() {
            Some("--json") => {
                out.json = true;
                continue;
            }
            Some("--source") => &mut out.source,
            Some("--target") => &mut out.target,
            Some(flag) if flag.starts_with("--") => return None,
            _ => {
                if out.file.replace(Path::new(arg)).is_some() {
                    return None;
                }
                continue;
            }
        };
        if slot.replace(Path::new(args.next()?)).is_some() {
            return None;
        }
    }
    // A source profile is only ever compared with a target.
    (out.source.is_none() || out.target.is_some()).then_some(out)
}

fn load<T>(
    path: &Path,
    limits: &Limits,
    decode: fn(&[u8], &Limits) -> Result<T, Error>,
) -> Option<T> {
    let report = |error: &dyn std::fmt::Display| {
        eprintln!("machinekit: {}: {error}", path.display());
    };
    let bytes = read_bounded(path, limits).map_err(|e| report(&e)).ok()?;
    decode(&bytes, limits).map_err(|e| report(&e)).ok()
}

fn print_text(out: &mut impl Write, report: &Report, checks: &[String]) -> io::Result<()> {
    for f in &report.findings {
        write!(out, "{}: ", f.severity)?;
        if let Some(vp) = f.vp {
            write!(out, "vp{vp}: ")?;
        }
        writeln!(out, "{}: {}", f.check, f.detail)?;
    }
    let blockers = report.count(BLOCKER);
    writeln!(out, "checks: {}", checks.join(", "))?;
    writeln!(
        out,
        "{blockers} blocker(s), {} warning(s), {} unknown(s)",
        report.count(WARNING),
        report.count(UNKNOWN)
    )?;
    if blockers == 0 {
        writeln!(out, "no blocker found among these checks")?;
    }
    Ok(())
}

fn print_json(
    out: &mut impl Write,
    args: &Args<'_>,
    file: &Path,
    report: &Report,
    checks: &[String],
) -> io::Result<()> {
    let path =
        |p: Option<&Path>| p.map_or_else(|| "null".into(), |p| json_string(&p.to_string_lossy()));
    write!(
        out,
        "{{\"file\":{},\"source\":{},\"target\":{},\"findings\":[",
        path(Some(file)),
        path(args.source),
        path(args.target)
    )?;
    for (i, f) in report.findings.iter().enumerate() {
        let comma = if i == 0 { "" } else { "," };
        let vp = f.vp.map_or_else(|| "null".into(), |vp| vp.to_string());
        write!(
            out,
            "{comma}{{\"severity\":\"{}\",\"check\":{},\"vp\":{vp},\"detail\":{}}}",
            f.severity,
            json_string(&f.check),
            json_string(&f.detail)
        )?;
    }
    let checks: Vec<String> = checks.iter().map(|c| json_string(c)).collect();
    writeln!(
        out,
        "],\"checks\":[{}],\"blockers\":{}}}",
        checks.join(","),
        report.count(BLOCKER)
    )
}

/// The findings and the names of the checks run, or `None` once the reason has been printed.
fn examine(args: &Args<'_>, file: &Path, limits: &Limits) -> Option<(Report, Vec<String>)> {
    let state = load(file, limits, MachineState::from_bytes)?;
    let profiles = match args.target {
        Some(target) => {
            let source = match args.source {
                Some(path) => load(path, limits, profile::source)?,
                None => SourceProfile::default(),
            };
            Some((source, load(target, limits, profile::target)?))
        }
        None => None,
    };

    let mut report = Report {
        findings: Vec::new(),
        max: limits.max_count,
    };
    let mut checks = vec![String::from("state")];
    let run = |report: &mut Report, checks: &mut Vec<String>| {
        state_checks(&state, report)?;
        let Some((source, target)) = &profiles else {
            return Ok(());
        };
        checks.extend(MATRIX.iter().map(|row| format!("{:?}", row.check)));
        if let Err(refusal) = compat::check(source, target) {
            for blocker in refusal.blockers() {
                report.add(
                    BLOCKER,
                    format!("{:?}", blocker.check()),
                    None,
                    format!("{blocker:?}"),
                )?;
            }
        }
        Ok::<(), Error>(())
    };
    if let Err(error) = run(&mut report, &mut checks) {
        eprintln!("machinekit: {}: {error}", file.display());
        return None;
    }
    Some((report, checks))
}

/// Runs the command on the arguments after `validate`; `None` for a usage error.
pub fn run(args: &[OsString]) -> Option<u8> {
    let args = parse_args(args)?;
    let file = args.file?;
    let limits = Limits::default();
    let Some((report, checks)) = examine(&args, file, &limits) else {
        return Some(2);
    };
    let mut out = io::BufWriter::new(io::stdout().lock());
    let written = if args.json {
        print_json(&mut out, &args, file, &report, &checks)
    } else {
        print_text(&mut out, &report, &checks)
    };
    Some(match written.and_then(|()| out.flush()) {
        Ok(()) => u8::from(report.count(BLOCKER) != 0),
        Err(error) => {
            eprintln!("machinekit: cannot write output: {error}");
            2
        }
    })
}

#[cfg(test)]
mod tests {
    use super::Report;
    use machinekit_core::Error;

    #[test]
    fn findings_are_bounded() {
        let mut report = Report {
            findings: Vec::new(),
            max: 2,
        };
        for _ in 0..2 {
            report.add("warning", "a", None, "b").unwrap();
        }
        assert!(matches!(
            report.add("warning", "a", None, "b"),
            Err(Error::Limit {
                limit: "max_count",
                ..
            })
        ));
    }
}
