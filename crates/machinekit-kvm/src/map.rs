//! Mapping to `machinekit-model`, and the account of what did not map.
//!
//! Nothing is dropped silently: a value the model cannot hold, a value that does not fit its field, a reading no
//! source confirms, and a model field the input does not supply each become a [`Gap`]. Padding and reserved bytes are
//! reported only when they are not zero.
//!
//! KVM keeps no RTC, CMOS or HPET state in these structures, so the model's [`Rtc`](machinekit_model::chipset::Rtc)
//! is never produced here.

use machinekit_core::{Budget, Limits, Result};
use machinekit_model::chipset::{Access, IoApic, Pic, PitChannel, RedirectionEntry};
use machinekit_model::codec::VpState;
use machinekit_model::lapic::{LapicPage, PAGE_LEN};
use machinekit_model::msr::{self, ApicBase, MsrSet};
use machinekit_model::regs::{
    Gpr, Registers, Segment as ModelSegment, SegmentAttributes, TableRegister,
};

use crate::{
    DebugRegs, Dtable, Events, Fpu, IoapicState, LAPIC_LEN, Lapic, MpState, Msrs, PicState,
    PitState, Regs, Segment, Sregs, Sregs2, Xcrs, Xsave,
};

/// Why something is in the account.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GapKind {
    /// The model has no field for it.
    NoHome,
    /// The model has a field, and this value does not fit it.
    DoesNotFit,
    /// Mapped, on a reading of the source that it does not state.
    Assumed,
    /// The model has a field the input does not supply; it holds a default, or the part is absent.
    NotSupplied,
    /// Two inputs disagree.
    Conflict,
}

/// One entry of the account.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Gap {
    /// The KVM field, or the model field for [`GapKind::NotSupplied`].
    pub field: &'static str,
    /// Array position (channel, pin, slot); 0 otherwise.
    pub index: u32,
    /// Why.
    pub kind: GapKind,
    /// The source bytes, little-endian. Empty for [`GapKind::NotSupplied`], and where the entry is about a whole input
    /// structure, which the caller still holds.
    pub value: Vec<u8>,
}

#[derive(Default)]
struct Account(Vec<Gap>);

impl Account {
    fn add(&mut self, field: &'static str, index: u32, kind: GapKind, value: &[u8]) {
        self.0.push(Gap {
            field,
            index,
            kind,
            value: value.to_vec(),
        });
    }

    fn missing(&mut self, field: &'static str) {
        self.add(field, 0, GapKind::NotSupplied, &[]);
    }

    /// Kept only if some byte is not zero.
    fn nonzero(&mut self, field: &'static str, index: u32, value: &[u8]) {
        if value.iter().any(|&b| b != 0) {
            self.add(field, index, GapKind::NoHome, value);
        }
    }

    /// A byte that should be 0 or 1.
    fn flag(&mut self, field: &'static str, index: u32, value: u8) -> bool {
        if value > 1 {
            self.add(field, index, GapKind::DoesNotFit, &[value]);
        }
        value != 0
    }
}

fn words(values: &[u64]) -> Vec<u8> {
    values.iter().flat_map(|v| v.to_le_bytes()).collect()
}

fn segment(s: &Segment, index: u32, gaps: &mut Account) -> ModelSegment {
    if s.kind > 15 {
        gaps.add("segment.type", index, GapKind::DoesNotFit, &[s.kind]);
    }
    if s.dpl > 3 {
        gaps.add("segment.dpl", index, GapKind::DoesNotFit, &[s.dpl]);
    }
    gaps.nonzero("segment.padding", index, &[s.padding]);
    ModelSegment {
        selector: s.selector,
        base: s.base,
        limit: s.limit,
        attributes: SegmentAttributes {
            kind: s.kind & 15,
            code_or_data: gaps.flag("segment.s", index, s.s),
            dpl: s.dpl & 3,
            present: gaps.flag("segment.present", index, s.present),
            avl: gaps.flag("segment.avl", index, s.avl),
            long: gaps.flag("segment.l", index, s.l),
            db: gaps.flag("segment.db", index, s.db),
            granularity: gaps.flag("segment.g", index, s.g),
            unusable: gaps.flag("segment.unusable", index, s.unusable),
        },
    }
}

fn table(t: &Dtable, index: u32, gaps: &mut Account) -> TableRegister {
    let padding: Vec<u8> = t.padding.iter().flat_map(|v| v.to_le_bytes()).collect();
    gaps.nonzero("dtable.padding", index, &padding);
    TableRegister {
        base: t.base,
        limit: t.limit,
    }
}

fn registers(r: &Regs, s: &Sregs, debug: Option<&DebugRegs>, gaps: &mut Account) -> Registers {
    let mut out = Registers::default();
    // The order of `kvm_regs`, which is not the encoding order.
    let order = [
        Gpr::Rax,
        Gpr::Rbx,
        Gpr::Rcx,
        Gpr::Rdx,
        Gpr::Rsi,
        Gpr::Rdi,
        Gpr::Rsp,
        Gpr::Rbp,
        Gpr::R8,
        Gpr::R9,
        Gpr::R10,
        Gpr::R11,
        Gpr::R12,
        Gpr::R13,
        Gpr::R14,
        Gpr::R15,
    ];
    for (register, value) in order.into_iter().zip(r.gpr) {
        out.set_gpr(register, value);
    }
    out.rip = r.rip;
    out.rflags = r.rflags;
    // The index of a segment gap is the model's order, es cs ss ds fs gs ldtr tr, not the order of `kvm_sregs`,
    // so that one index means one register wherever it is reported.
    out.cs = segment(&s.cs, 1, gaps);
    out.ds = segment(&s.ds, 3, gaps);
    out.es = segment(&s.es, 0, gaps);
    out.fs = segment(&s.fs, 4, gaps);
    out.gs = segment(&s.gs, 5, gaps);
    out.ss = segment(&s.ss, 2, gaps);
    out.tr = segment(&s.tr, 7, gaps);
    out.ldtr = segment(&s.ldt, 6, gaps);
    out.gdtr = table(&s.gdt, 0, gaps);
    out.idtr = table(&s.idt, 1, gaps);
    out.cr0 = s.cr0;
    out.cr2 = s.cr2;
    out.cr3 = s.cr3;
    out.cr4 = s.cr4;
    out.cr8 = s.cr8;
    out.efer = s.efer;
    if let Some(d) = debug {
        out.dr = d.db;
        out.dr6 = d.dr6;
        out.dr7 = d.dr7;
    } else {
        gaps.missing("dr0-dr3, dr6, dr7");
    }
    out
}

/// The structures read for one vCPU. Any may be absent.
#[derive(Debug, Clone, Default)]
pub struct Vcpu {
    /// `KVM_GET_REGS`.
    pub regs: Option<Regs>,
    /// `KVM_GET_SREGS`.
    pub sregs: Option<Sregs>,
    /// `KVM_GET_SREGS2`; used instead of `sregs` when both are given.
    pub sregs2: Option<Sregs2>,
    /// `KVM_GET_DEBUGREGS`.
    pub debugregs: Option<DebugRegs>,
    /// `KVM_GET_MSRS`.
    pub msrs: Option<Msrs>,
    /// `KVM_GET_LAPIC`.
    pub lapic: Option<Lapic>,
    /// `KVM_GET_XSAVE`.
    pub xsave: Option<Xsave>,
    /// `KVM_GET_XCRS`.
    pub xcrs: Option<Xcrs>,
    /// `KVM_GET_FPU`.
    pub fpu: Option<Fpu>,
    /// `KVM_GET_VCPU_EVENTS`.
    pub events: Option<Events>,
    /// `KVM_GET_MP_STATE`.
    pub mp_state: Option<MpState>,
}

/// A vCPU in the model, and the account.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MappedVcpu {
    /// The model's state. Register files need both the general and the special registers.
    pub vp: VpState,
    /// What did not map.
    pub gaps: Vec<Gap>,
}

impl Vcpu {
    /// Maps the structures to virtual processor `index`.
    ///
    /// # Errors
    ///
    /// [`machinekit_core::Error::Limit`] if `limits` do not allow the APIC page or the XSAVE copy.
    pub fn to_model(&self, index: u32, limits: &Limits) -> Result<MappedVcpu> {
        let mut gaps = Account::default();
        let mut budget = Budget::new(limits);
        let mut vp = VpState {
            index,
            ..VpState::default()
        };

        if let (Some(a), Some(b)) = (&self.sregs, &self.sregs2) {
            let mut common = b.common;
            common.interrupt_bitmap = a.interrupt_bitmap;
            if *a != common {
                gaps.add("sregs differs from sregs2", 0, GapKind::Conflict, &[]);
            }
        }
        let sregs = self
            .sregs2
            .as_ref()
            .map(|s| &s.common)
            .or(self.sregs.as_ref());
        if let Some(s) = &self.sregs {
            let bitmap = words(&s.interrupt_bitmap);
            gaps.nonzero("sregs.interrupt_bitmap", 0, &bitmap);
        }
        if let Some(s) = &self.sregs2 {
            gaps.nonzero("sregs2.flags", 0, &s.flags.to_le_bytes());
            gaps.nonzero("sregs2.pdptrs", 0, &words(&s.pdptrs));
        }

        match (&self.regs, sregs) {
            (Some(r), Some(s)) => {
                vp.registers = Some(registers(r, s, self.debugregs.as_ref(), &mut gaps));
            }
            (Some(r), None) => {
                let mut bytes = words(&r.gpr);
                bytes.extend(words(&[r.rip, r.rflags]));
                gaps.add("regs without sregs", 0, GapKind::NoHome, &bytes);
            }
            (None, Some(_)) => gaps.missing("general registers, rip, rflags"),
            (None, None) => {}
        }
        if vp.registers.is_none() {
            // Segments and control registers have nowhere to go without a register file.
            if sregs.is_some() {
                gaps.add("sregs without regs", 0, GapKind::NoHome, &[]);
            }
            if let Some(d) = &self.debugregs {
                let mut all = d.db.to_vec();
                all.extend([d.dr6, d.dr7]);
                gaps.add(
                    "debugregs without registers",
                    0,
                    GapKind::NoHome,
                    &words(&all),
                );
            }
        }
        if let Some(d) = &self.debugregs {
            gaps.nonzero("debugregs.flags", 0, &d.flags.to_le_bytes());
            gaps.nonzero("debugregs.reserved", 0, &words(&d.reserved));
        }

        vp.msrs = self.msr_set(sregs, &mut gaps, &mut budget)?;

        if let Some(lapic) = &self.lapic {
            let mut page = [0; PAGE_LEN];
            page[..LAPIC_LEN].copy_from_slice(lapic.regs.as_ref());
            budget.charge(PAGE_LEN as u64)?;
            vp.lapic = Some(LapicPage::from_bytes(&page, limits)?);
            let x2 = sregs.is_some_and(|s| ApicBase(s.apic_base).x2apic());
            if x2 {
                // The model reads the ID as the xAPIC byte at bits 31:24.
                gaps.add(
                    "lapic.id (x2APIC)",
                    0,
                    GapKind::DoesNotFit,
                    &lapic.regs[0x20..0x24],
                );
            }
        }
        if let Some(x) = &self.xsave {
            let mut bytes = budget.vec::<u8>(x.bytes.len() as u64)?;
            bytes.extend_from_slice(&x.bytes);
            vp.xsave = Some(bytes);
        }
        self.without_home(&mut gaps);
        Ok(MappedVcpu { vp, gaps: gaps.0 })
    }

    fn msr_set(
        &self,
        sregs: Option<&Sregs>,
        gaps: &mut Account,
        budget: &mut Budget,
    ) -> Result<Option<MsrSet>> {
        if self.msrs.is_none() && sregs.is_none() {
            return Ok(None);
        }
        let mut set = MsrSet::new();
        if let Some(list) = &self.msrs {
            budget.charge_items::<msr::MsrValue>(list.entries.len() as u64 * 2)?;
            gaps.nonzero("msrs.pad", 0, &list.pad.to_le_bytes());
            for (i, e) in (0..).zip(&list.entries) {
                gaps.nonzero("msr_entry.reserved", i, &e.reserved.to_le_bytes());
                set.push(e.index, e.data);
            }
        }
        if let Some(s) = sregs {
            match set.get(msr::APIC_BASE) {
                None => set.push(msr::APIC_BASE, s.apic_base),
                Some(v) if v != s.apic_base => {
                    gaps.add(
                        "sregs.apic_base",
                        0,
                        GapKind::Conflict,
                        &s.apic_base.to_le_bytes(),
                    );
                }
                Some(_) => {}
            }
            if set.get(msr::EFER).is_some_and(|v| v != s.efer) {
                gaps.add("sregs.efer", 0, GapKind::Conflict, &s.efer.to_le_bytes());
            }
        }
        Ok(Some(set))
    }

    /// The structures the model has no place for at all.
    fn without_home(&self, gaps: &mut Account) {
        if let Some(x) = &self.xcrs {
            for (i, xcr) in (0..).zip(&x.xcrs) {
                let mut bytes = xcr.xcr.to_le_bytes().to_vec();
                if i < x.nr_xcrs {
                    bytes.extend(xcr.value.to_le_bytes());
                    gaps.add("xcrs (number, value)", i, GapKind::NoHome, &bytes);
                    gaps.nonzero("xcr.reserved", i, &xcr.reserved.to_le_bytes());
                } else {
                    // Past `nr_xcrs`: nothing should be here, so the whole slot is reported if anything is.
                    bytes.extend(xcr.reserved.to_le_bytes());
                    bytes.extend(xcr.value.to_le_bytes());
                    if bytes.iter().any(|&b| b != 0) {
                        gaps.add("xcrs.unused_slot", i, GapKind::NoHome, &bytes);
                    }
                }
            }
            gaps.nonzero("xcrs.flags", 0, &x.flags.to_le_bytes());
            gaps.nonzero("xcrs.padding", 0, &words(&x.padding));
        }
        if let Some(f) = &self.fpu {
            let mut bytes = f.fpr.concat();
            bytes.extend(f.fcw.to_le_bytes());
            bytes.extend(f.fsw.to_le_bytes());
            bytes.extend([f.ftwx, f.pad1]);
            bytes.extend(f.last_opcode.to_le_bytes());
            bytes.extend(words(&[f.last_ip, f.last_dp]));
            bytes.extend(f.xmm.concat());
            bytes.extend(f.mxcsr.to_le_bytes());
            bytes.extend(f.pad2.to_le_bytes());
            gaps.add("fpu", 0, GapKind::NoHome, &bytes);
        }
        if let Some(e) = &self.events {
            events(e, gaps);
        }
        if let Some(m) = &self.mp_state {
            gaps.add("mp_state", 0, GapKind::NoHome, &m.mp_state.to_le_bytes());
        }
    }
}

fn events(e: &Events, gaps: &mut Account) {
    let exception = [
        e.exception_injected,
        e.exception_nr,
        e.exception_has_error_code,
        e.exception_pending,
    ];
    let interrupt = [
        e.interrupt_injected,
        e.interrupt_nr,
        e.interrupt_soft,
        e.interrupt_shadow,
    ];
    let smi = [
        e.smi_smm,
        e.smi_pending,
        e.smi_smm_inside_nmi,
        e.smi_latched_init,
    ];
    // Reported even when zero: "nothing pending" is state too.
    for (field, value) in [
        ("events.exception", &exception[..]),
        (
            "events.exception.error_code",
            &e.exception_error_code.to_le_bytes(),
        ),
        ("events.interrupt", &interrupt),
        ("events.nmi", &[e.nmi_injected, e.nmi_pending, e.nmi_masked]),
        ("events.sipi_vector", &e.sipi_vector.to_le_bytes()),
        ("events.flags", &e.flags.to_le_bytes()),
        ("events.smi", &smi),
        ("events.triple_fault", &[e.triple_fault_pending]),
        ("events.exception_has_payload", &[e.exception_has_payload]),
        (
            "events.exception_payload",
            &e.exception_payload.to_le_bytes(),
        ),
    ] {
        gaps.add(field, 0, GapKind::NoHome, value);
    }
    gaps.nonzero("events.nmi.pad", 0, &[e.nmi_pad]);
    gaps.nonzero("events.reserved", 0, &e.reserved);
}

impl PicState {
    /// The model's 8259A.
    ///
    /// Assumed: `priority_add` is the highest-priority level (so the lowest is the one before it), `irq_base` is
    /// `ICW2`, a non-zero `read_reg_select` selects `ISR`. The model's `awaiting_icw` and `ICW1`/`ICW3` are not
    /// derived.
    #[must_use]
    pub fn to_model(&self) -> (Pic, Vec<Gap>) {
        let mut gaps = Account::default();
        gaps.add(
            "pic.priority_add",
            0,
            GapKind::Assumed,
            &[self.priority_add],
        );
        if self.priority_add > 7 {
            gaps.add(
                "pic.priority_add",
                0,
                GapKind::DoesNotFit,
                &[self.priority_add],
            );
        }
        gaps.add("pic.irq_base", 0, GapKind::Assumed, &[self.irq_base]);
        gaps.add(
            "pic.read_reg_select",
            0,
            GapKind::Assumed,
            &[self.read_reg_select],
        );
        let auto_eoi = gaps.flag("pic.auto_eoi", 0, self.auto_eoi);
        let nested = gaps.flag(
            "pic.special_fully_nested_mode",
            0,
            self.special_fully_nested_mode,
        );
        let pic = Pic {
            // ICW4 bit 1 is automatic EOI, bit 4 special fully nested mode.
            icw: [
                0,
                self.irq_base,
                0,
                (u8::from(auto_eoi) << 1) | (u8::from(nested) << 4),
            ],
            awaiting_icw: 0,
            imr: self.imr,
            irr: self.irr,
            isr: self.isr,
            lowest_priority: self.priority_add.wrapping_add(7) & 7,
            special_mask: gaps.flag("pic.special_mask", 0, self.special_mask),
            read_isr: self.read_reg_select != 0,
            poll: gaps.flag("pic.poll", 0, self.poll),
            rotate_on_auto_eoi: gaps.flag("pic.rotate_on_auto_eoi", 0, self.rotate_on_auto_eoi),
        };
        gaps.missing("pic.icw1, pic.icw3, pic.awaiting_icw");
        for (field, value) in [
            ("pic.last_irr", self.last_irr),
            ("pic.init_state", self.init_state),
            ("pic.init4", self.init4),
            ("pic.elcr", self.elcr),
            ("pic.elcr_mask", self.elcr_mask),
        ] {
            gaps.add(field, 0, GapKind::NoHome, &[value]);
        }
        (pic, gaps.0)
    }
}

impl IoapicState {
    /// The model's I/O APIC.
    ///
    /// Assumed: an `id` below 16 is the ID number, which the model holds in bits 27:24.
    #[must_use]
    pub fn to_model(&self) -> (IoApic, Vec<Gap>) {
        let mut gaps = Account::default();
        let mut out = IoApic::default();
        gaps.missing("ioapic.version, ioapic.arbitration");
        if let Ok(select) = u8::try_from(self.ioregsel) {
            out.select = select;
        } else {
            gaps.add(
                "ioapic.ioregsel",
                0,
                GapKind::DoesNotFit,
                &self.ioregsel.to_le_bytes(),
            );
        }
        if self.id < 16 {
            out.id = self.id << 24;
            gaps.add("ioapic.id", 0, GapKind::Assumed, &self.id.to_le_bytes());
        } else {
            gaps.add("ioapic.id", 0, GapKind::DoesNotFit, &self.id.to_le_bytes());
        }
        out.irr = self.irr;
        out.redirection = self.redirtbl.map(RedirectionEntry);
        gaps.add(
            "ioapic.base_address",
            0,
            GapKind::NoHome,
            &self.base_address.to_le_bytes(),
        );
        gaps.nonzero("ioapic.pad", 0, &self.pad.to_le_bytes());
        (out, gaps.0)
    }
}

impl PitState {
    /// The model's three counters.
    ///
    /// Assumed: `rw_mode` 1, 2, 3 are the 8254 control word's low, high and low-then-high; `mode` is the control
    /// word's mode number. A `count` of 65536 is the model's 0, as on the 8254.
    #[must_use]
    pub fn to_model(&self) -> ([PitChannel; 3], Vec<Gap>) {
        let mut gaps = Account::default();
        let mut out = [PitChannel::default(); 3];
        for (i, (s, ch)) in (0..).zip(self.channels.iter().zip(&mut out)) {
            ch.count = u16::try_from(s.count).unwrap_or(0);
            if s.count > 0x1_0000 {
                gaps.add("pit.count", i, GapKind::DoesNotFit, &s.count.to_le_bytes());
            }
            ch.access = match s.rw_mode {
                1 => Access::Low,
                2 => Access::High,
                3 => Access::LowHigh,
                _ => {
                    gaps.add("pit.rw_mode", i, GapKind::DoesNotFit, &[s.rw_mode]);
                    Access::default()
                }
            };
            gaps.add("pit.rw_mode", i, GapKind::Assumed, &[s.rw_mode]);
            if s.mode > 7 {
                gaps.add("pit.mode", i, GapKind::DoesNotFit, &[s.mode]);
            }
            ch.mode_bits = s.mode & 7;
            gaps.add("pit.mode", i, GapKind::Assumed, &[s.mode]);
            ch.bcd = gaps.flag("pit.bcd", i, s.bcd);
            ch.gate = gaps.flag("pit.gate", i, s.gate);
            // The latch flags may say which bytes are still to be read; the model only holds "latched".
            if s.count_latched != 0 {
                ch.latched_count = Some(s.latched_count);
                gaps.add("pit.count_latched", i, GapKind::NoHome, &[s.count_latched]);
            } else {
                gaps.nonzero("pit.latched_count", i, &s.latched_count.to_le_bytes());
            }
            if s.status_latched != 0 {
                ch.latched_status = Some(s.status);
            } else {
                gaps.nonzero("pit.status", i, &[s.status]);
            }
            gaps.add("pit.read_state", i, GapKind::NoHome, &[s.read_state]);
            gaps.add("pit.write_state", i, GapKind::NoHome, &[s.write_state]);
            gaps.add("pit.write_latch", i, GapKind::NoHome, &[s.write_latch]);
            gaps.add(
                "pit.count_load_time",
                i,
                GapKind::NoHome,
                &s.count_load_time.to_le_bytes(),
            );
        }
        gaps.missing(
            "pit.current, pit.out, pit.null_count, pit.read_high_next, pit.write_high_next",
        );
        if let Some(flags) = self.flags {
            gaps.add("pit.flags", 0, GapKind::NoHome, &flags.to_le_bytes());
        }
        let reserved: Vec<u8> = self.reserved.iter().flat_map(|v| v.to_le_bytes()).collect();
        gaps.nonzero("pit.reserved", 0, &reserved);
        (out, gaps.0)
    }
}
