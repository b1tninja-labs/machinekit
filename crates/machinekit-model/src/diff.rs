//! Field-level comparison of two states (`docs/architecture.md` §Diff).
//!
//! A state is flattened to `(path, value)` pairs in one fixed order: the container version, then each virtual
//! processor in index order (registers, MSRs by address, APIC page, XSAVE area, other blobs), then the sections that
//! are not decoded, by id. Opaque bytes are compared by length and 64-bit FNV-1a hash. That hash finds accidental
//! differences; it does not resist bytes made to collide.

use std::cmp::Ordering;
use std::fmt;

use machinekit_core::{Budget, Error, Limits, Result};

use crate::codec::{MachineState, VpState};
use crate::lapic::{LapicPage, PAGE_LEN, offset};
use crate::msr;
use crate::regs::{Gpr, Registers};

/// `HV_X64_MSR_TIME_REF_COUNT`; its table entry in [`crate::msr`] is unconfirmed.
const TIME_REF_COUNT: u32 = 0x4000_0020;

/// Whether a path changes while a guest does nothing: the time-stamp counter, the reference counter and the APIC
/// timer's current count.
#[must_use]
pub fn is_volatile(path: &str) -> bool {
    let msr = |index: u32| format!(".msr.0x{index:08X}");
    path.ends_with(&msr(crate::msr::TSC))
        || path.ends_with(&msr(TIME_REF_COUNT))
        || (path.starts_with("lapic.") && path.ends_with(".timer_current"))
}

/// One compared value.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Value {
    /// A number.
    Uint(u64),
    /// A flag.
    Bool(bool),
    /// Bytes that are not interpreted.
    Opaque {
        /// How many.
        len: u64,
        /// Their 64-bit FNV-1a hash.
        fnv1a64: u64,
    },
}

impl fmt::Display for Value {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Uint(value) => write!(f, "0x{value:X}"),
            Self::Bool(value) => write!(f, "{value}"),
            Self::Opaque { len, fnv1a64 } => {
                write!(f, "opaque len={len} fnv1a64={fnv1a64:016x}")
            }
        }
    }
}

/// The 64-bit FNV-1a hash.
#[must_use]
pub fn fnv1a64(bytes: &[u8]) -> u64 {
    bytes.iter().fold(0xCBF2_9CE4_8422_2325, |hash, &byte| {
        (hash ^ u64::from(byte)).wrapping_mul(0x0100_0000_01B3)
    })
}

fn opaque(bytes: &[u8]) -> Value {
    Value::Opaque {
        len: bytes.len() as u64,
        fnv1a64: fnv1a64(bytes),
    }
}

/// Where an entry sorts: area (version, processors, sections), processor or section id, part, item, repeat.
type Key = [u64; 5];

/// One flattened field.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Field {
    key: Key,
    /// Such as `vp0.rip`, `vp0.msr.0xC0000080` or `lapic.vp0.irr[3]`.
    pub path: String,
    /// Its value.
    pub value: Value,
}

struct Flat {
    fields: Vec<Field>,
    /// `None` when the caller asked for no bound.
    budget: Option<Budget>,
    /// The first limit passed; nothing is added after it.
    over: Option<Error>,
}

impl Flat {
    fn push(&mut self, key: Key, path: String, value: Value) {
        if self.over.is_some() {
            return;
        }
        if let Some(budget) = &mut self.budget {
            // Twice the field, for the growth of the list and the sort.
            let bytes = 2 * size_of::<Field>() as u64 + path.len() as u64;
            if let Err(error) = budget.charge(bytes) {
                self.over = Some(error);
                return;
            }
        }
        self.fields.push(Field { key, path, value });
    }

    fn registers(&mut self, vp: u64, r: &Registers) {
        let mut n = 0;
        let mut put = |name: String, value: u64| {
            self.push(
                [1, vp, 0, n, 0],
                format!("vp{vp}.{name}"),
                Value::Uint(value),
            );
            n += 1;
        };
        for register in Gpr::ALL {
            put(format!("{register:?}").to_lowercase(), r.gpr(register));
        }
        put("rip".into(), r.rip);
        put("rflags".into(), r.rflags);
        for (name, s) in [
            ("es", r.es),
            ("cs", r.cs),
            ("ss", r.ss),
            ("ds", r.ds),
            ("fs", r.fs),
            ("gs", r.gs),
            ("ldtr", r.ldtr),
            ("tr", r.tr),
        ] {
            put(format!("{name}.selector"), s.selector.into());
            put(format!("{name}.base"), s.base);
            put(format!("{name}.limit"), s.limit.into());
            put(format!("{name}.attributes"), s.attributes.to_vmx().into());
        }
        for (name, t) in [("gdtr", r.gdtr), ("idtr", r.idtr)] {
            put(format!("{name}.base"), t.base);
            put(format!("{name}.limit"), t.limit.into());
        }
        let [dr0, dr1, dr2, dr3] = r.dr;
        for (name, value) in [
            ("cr0", r.cr0),
            ("cr2", r.cr2),
            ("cr3", r.cr3),
            ("cr4", r.cr4),
            ("cr8", r.cr8),
            ("dr0", dr0),
            ("dr1", dr1),
            ("dr2", dr2),
            ("dr3", dr3),
            ("dr6", r.dr6),
            ("dr7", r.dr7),
            ("efer", r.efer),
        ] {
            put(name.into(), value);
        }
    }

    /// The architectural registers by name, and every other byte of the page as one opaque value.
    fn lapic(&mut self, vp: u64, page: &LapicPage) {
        const SINGLE: [(&str, usize); 21] = [
            ("id", offset::ID),
            ("version", offset::VERSION),
            ("tpr", offset::TPR),
            ("apr", offset::APR),
            ("ppr", offset::PPR),
            ("ldr", offset::LDR),
            ("dfr", offset::DFR),
            ("svr", offset::SVR),
            ("esr", offset::ESR),
            ("lvt_cmci", offset::LVT_CMCI),
            ("icr_low", offset::ICR_LOW),
            ("icr_high", offset::ICR_HIGH),
            ("lvt_timer", offset::LVT_TIMER),
            ("lvt_thermal", offset::LVT_THERMAL),
            ("lvt_perf", offset::LVT_PERF),
            ("lvt_lint0", offset::LVT_LINT0),
            ("lvt_lint1", offset::LVT_LINT1),
            ("lvt_error", offset::LVT_ERROR),
            ("timer_initial", offset::TIMER_INITIAL),
            ("timer_current", offset::TIMER_CURRENT),
            ("timer_divide", offset::TIMER_DIVIDE),
        ];
        let mut registers: Vec<(String, usize)> = SINGLE
            .iter()
            .map(|&(name, at)| (name.to_owned(), at))
            .collect();
        for (name, base) in [
            ("isr", offset::ISR),
            ("tmr", offset::TMR),
            ("irr", offset::IRR),
        ] {
            registers.extend((0..8).map(|i| (format!("{name}[{i}]"), base + 16 * i)));
        }
        registers.sort_by_key(|&(_, at)| at);

        let mut rest = page.as_bytes().to_vec();
        for (name, at) in registers {
            let value = page.reg(at).unwrap_or_default();
            self.push(
                [1, vp, 2, at as u64, 0],
                format!("lapic.vp{vp}.{name}"),
                Value::Uint(value.into()),
            );
            rest[at..at + 4].fill(0);
        }
        // The length stays the page's: the named registers are zeroed, not cut out.
        self.push(
            [1, vp, 2, PAGE_LEN as u64, 0],
            format!("lapic.vp{vp}.unnamed"),
            opaque(&rest),
        );
    }

    fn vp(&mut self, state: &VpState) {
        let vp = u64::from(state.index);
        if let Some(r) = &state.registers {
            self.registers(vp, r);
        }
        if let Some(set) = &state.msrs {
            // So that an empty list differs from no list.
            self.push(
                [1, vp, 1, 0, 0],
                format!("vp{vp}.msr.count"),
                Value::Uint(set.entries().len() as u64),
            );
            let mut entries = set.entries().to_vec();
            // Stable: repeats of one address keep their order.
            entries.sort_by_key(|e| e.index);
            let mut repeat = 0;
            let mut last = None;
            for msr::MsrValue { index, value } in entries {
                repeat = if last == Some(index) { repeat + 1 } else { 0 };
                last = Some(index);
                let mut path = format!("vp{vp}.msr.0x{index:08X}");
                if repeat != 0 {
                    path = format!("{path}#{repeat}");
                }
                self.push(
                    [1, vp, 1, u64::from(index) + 1, repeat],
                    path,
                    Value::Uint(value),
                );
            }
        }
        if let Some(page) = &state.lapic {
            self.lapic(vp, page);
        }
        if let Some(area) = &state.xsave {
            self.push([1, vp, 3, 0, 0], format!("vp{vp}.xsave"), opaque(area));
        }
        for blob in &state.blobs {
            self.push(
                [1, vp, 4, blob.kind.into(), 0],
                format!("vp{vp}.blob[{}]", blob.kind),
                opaque(&blob.bytes),
            );
        }
    }
}

/// Every field of a state, in the fixed order, volatile ones included.
#[must_use]
pub fn flatten(state: &MachineState) -> Vec<Field> {
    let mut flat = Flat {
        fields: Vec::new(),
        budget: None,
        over: None,
    };
    fill(&mut flat, state);
    flat.fields
}

/// Adds every field of `state` to `flat`, in the fixed order.
fn fill(flat: &mut Flat, state: &MachineState) {
    flat.push(
        [0; 5],
        "mkstate.minor".into(),
        Value::Uint(state.minor.into()),
    );
    for vp in &state.vps {
        flat.vp(vp);
    }
    for s in &state.sections {
        let id = u64::from(s.id);
        flat.push(
            [2, id, 0, 0, 0],
            format!("section[{id}].required"),
            Value::Bool(s.required),
        );
        flat.push([2, id, 1, 0, 0], format!("section[{id}]"), opaque(&s.body));
    }
    // A state built by hand need not be in order; a decoded one is, except its sections.
    flat.fields.sort_by_key(|f| f.key);
}

/// One path whose value differs, or that only one side has.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Difference {
    /// The field.
    pub path: String,
    /// The value in the first state.
    pub a: Option<Value>,
    /// The value in the second state.
    pub b: Option<Value>,
}

/// The differences from `a` to `b` in the fixed order. Volatile paths are left out unless `all`.
#[must_use]
pub fn diff(a: &MachineState, b: &MachineState, all: bool) -> Vec<Difference> {
    merge(flatten(a), flatten(b), all)
}

/// [`diff`] with the two field lists charged to one total. A state read under `limits` can still list many times its
/// own size in fields, so a caller with untrusted input should use this one.
///
/// # Errors
///
/// [`Error::Limit`] naming `max_alloc` or `max_total_alloc`.
pub fn diff_bounded(
    a: &MachineState,
    b: &MachineState,
    all: bool,
    limits: &Limits,
) -> Result<Vec<Difference>> {
    let mut flat = Flat {
        fields: Vec::new(),
        budget: Some(Budget::new(limits)),
        over: None,
    };
    fill(&mut flat, a);
    let first = std::mem::take(&mut flat.fields);
    fill(&mut flat, b);
    match flat.over {
        Some(error) => Err(error),
        None => Ok(merge(first, flat.fields, all)),
    }
}

fn merge(a: Vec<Field>, b: Vec<Field>, all: bool) -> Vec<Difference> {
    let mut a = a.into_iter().peekable();
    let mut b = b.into_iter().peekable();
    let mut out = Vec::new();
    loop {
        let order = match (a.peek(), b.peek()) {
            (Some(x), Some(y)) => x.key.cmp(&y.key),
            (Some(_), None) => Ordering::Less,
            (None, Some(_)) => Ordering::Greater,
            (None, None) => break,
        };
        let x = if order == Ordering::Greater {
            None
        } else {
            a.next()
        };
        let y = if order == Ordering::Less {
            None
        } else {
            b.next()
        };
        let (va, vb) = (x.as_ref().map(|f| f.value), y.as_ref().map(|f| f.value));
        let Some(field) = x.or(y) else { break };
        if va != vb && (all || !is_volatile(&field.path)) {
            out.push(Difference {
                path: field.path,
                a: va,
                b: vb,
            });
        }
    }
    out
}
