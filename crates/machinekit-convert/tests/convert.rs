//! `ROADMAP.md` M8: nothing is dropped silently. All inputs are synthesised here.
#![cfg(all(feature = "whp", feature = "kvm"))]

use machinekit_convert::{
    At, Conversion, ConvertError, Item, KvmSource, KvmVcpu, LossKind, Machine, Output, Source,
    Stage, Target, convert,
};
use machinekit_core::{Error, Limits};
use machinekit_kvm::map::Vcpu;
use machinekit_kvm::{
    Cpuid, DebugRegs, Events, Fpu, Irqchip, Lapic, MpState, Msrs, PitState, Regs, Sregs, Sregs2,
    Xcrs, Xsave,
};
use machinekit_model::chipset::{Access, IoApic, Pic, PitChannel, RedirectionEntry, Rtc};
use machinekit_model::codec::{Blob, MachineState, OpaqueSection, VpState};
use machinekit_model::lapic::LapicPage;
use machinekit_model::msr::{self, MsrSet};
use machinekit_model::regs::{Registers, Segment, SegmentAttributes, TableRegister};
use machinekit_whp::plan::{GpaRange, ImportSource, VpImport};
use machinekit_whp::props::{ApicMode, CpuidResult, PartitionProperties};
use machinekit_whp::regmap::{self, VpRegisters};
use machinekit_whp::regnames::RegisterName;
use machinekit_whp::statetypes::StateType;

/// `IA32_PRED_CMD`: listed by the model as not saved.
const PRED_CMD: u32 = 0x49;

fn limits() -> Limits {
    Limits::default()
}

fn run(machine: &Machine, target: Target) -> Conversion {
    let source = Source::Machine(Box::new(machine.clone()));
    convert(&source, target, &limits()).expect("convert")
}

fn lost(c: &Conversion, item: Item) -> bool {
    c.report.lost().any(|l| l.item == item)
}

/// The output read back into the model, by the reader of the target.
fn read_back(c: &Conversion) -> Machine {
    match &c.output {
        Output::Mkstate(bytes) => Machine::from_mkstate(bytes, &limits()).expect("read back"),
        Output::Whp(vps) => {
            let vps = vps.iter().map(|vp| {
                let split = regmap::import(&vp.registers).expect("import");
                assert_eq!(split.kept, []);
                VpState {
                    index: vp.index,
                    registers: Some(split.registers),
                    msrs: (!split.msrs.entries().is_empty()).then_some(split.msrs),
                    ..VpState::default()
                }
            });
            Machine {
                state: MachineState {
                    vps: vps.collect(),
                    ..MachineState::default()
                },
                ..Machine::default()
            }
        }
    }
}

fn segment(n: u64) -> Segment {
    Segment {
        selector: 8,
        base: n << 12,
        limit: 0xFFFF,
        attributes: SegmentAttributes {
            kind: 3,
            code_or_data: true,
            present: true,
            ..SegmentAttributes::default()
        },
    }
}

fn baseline() -> Machine {
    let mut r = Registers {
        rip: 0x1000,
        rflags: 2,
        es: segment(1),
        cs: segment(2),
        ss: segment(3),
        ds: segment(4),
        fs: segment(5),
        gs: segment(6),
        ldtr: segment(7),
        tr: segment(8),
        cr0: 0x8000_0011,
        cr3: 0x5000,
        efer: 0x500,
        ..Registers::default()
    };
    r.gpr[0] = 7;
    let mut msrs = MsrSet::new();
    msrs.push(msr::STAR, 11);
    msrs.push(PRED_CMD, 1);
    msrs.push(0x1234, 12);
    Machine {
        state: MachineState {
            minor: 0,
            vps: vec![VpState {
                index: 0,
                registers: Some(r),
                msrs: Some(msrs),
                lapic: Some(LapicPage::default()),
                xsave: Some(vec![0; 576]),
                blobs: vec![Blob {
                    kind: 9,
                    bytes: vec![1],
                }],
            }],
            sections: vec![OpaqueSection {
                id: 100,
                required: false,
                body: vec![2],
            }],
        },
        ioapic: Some(IoApic::default()),
        pic_master: Some(Pic::default()),
        pic_slave: Some(Pic::default()),
        pit: Some([PitChannel::default(); 3]),
        rtc: Some(Rtc::default()),
    }
}

type Change = Box<dyn Fn(&mut Machine)>;
type SetSegment = fn(&mut Segment);

struct Mutation {
    name: String,
    item: Item,
    change: Change,
}

fn vp(m: &mut Machine) -> Option<&mut VpState> {
    m.state.vps.first_mut()
}

fn field(name: &'static str, index: u32) -> Item {
    Item::Field { name, index }
}

fn register_mutations(out: &mut Vec<Mutation>) {
    let mut add = |name: &'static str, index: u32, change: Box<dyn Fn(&mut Registers)>| {
        out.push(Mutation {
            name: format!("{name} {index}"),
            item: field(name, index),
            change: Box::new(move |m| {
                if let Some(r) = vp(m).and_then(|v| v.registers.as_mut()) {
                    change(r);
                }
            }),
        });
    };
    for i in 0..16u32 {
        add("gpr", i, Box::new(move |r| r.gpr[i as usize] = 0xABCD));
    }
    for i in 0..4u32 {
        add("dr", i, Box::new(move |r| r.dr[i as usize] = 0xABCD));
    }
    add("rip", 0, Box::new(|r| r.rip = 0xABCD));
    add("rflags", 0, Box::new(|r| r.rflags = 0x202));
    add("cr", 0, Box::new(|r| r.cr0 = 0x11));
    add("cr", 2, Box::new(|r| r.cr2 = 0xABCD));
    add("cr", 3, Box::new(|r| r.cr3 = 0xABCD));
    add("cr", 4, Box::new(|r| r.cr4 = 0x20));
    add("cr", 8, Box::new(|r| r.cr8 = 5));
    add("dr6", 0, Box::new(|r| r.dr6 = 1));
    add("dr7", 0, Box::new(|r| r.dr7 = 0x400));
    add("efer", 0, Box::new(|r| r.efer = 0xD01));
    let pick: [fn(&mut Registers) -> &mut Segment; 8] = [
        |r| &mut r.es,
        |r| &mut r.cs,
        |r| &mut r.ss,
        |r| &mut r.ds,
        |r| &mut r.fs,
        |r| &mut r.gs,
        |r| &mut r.ldtr,
        |r| &mut r.tr,
    ];
    let parts: [(&'static str, SetSegment); 12] = [
        ("segment.selector", |s| s.selector = 0x33),
        ("segment.base", |s| s.base = 0xABC_0000),
        ("segment.limit", |s| s.limit = 0x1234),
        ("segment.type", |s| s.attributes.kind = 11),
        ("segment.s", |s| s.attributes.code_or_data = false),
        ("segment.dpl", |s| s.attributes.dpl = 3),
        ("segment.present", |s| s.attributes.present = false),
        ("segment.avl", |s| s.attributes.avl = true),
        ("segment.l", |s| s.attributes.long = true),
        ("segment.db", |s| s.attributes.db = true),
        ("segment.g", |s| s.attributes.granularity = true),
        ("segment.unusable", |s| s.attributes.unusable = true),
    ];
    for (i, get) in (0..).zip(pick) {
        for (name, set) in parts {
            add(name, i, Box::new(move |r| set(get(r))));
        }
    }
    let tables: [fn(&mut Registers) -> &mut TableRegister; 2] = [|r| &mut r.gdtr, |r| &mut r.idtr];
    for (i, get) in (0..).zip(tables) {
        add("table.base", i, Box::new(move |r| get(r).base = 0xABCD));
        add("table.limit", i, Box::new(move |r| get(r).limit = 0x7F));
    }
}

fn mutations() -> Vec<Mutation> {
    let mut out = Vec::new();
    register_mutations(&mut out);
    let mut add = |name: &str, item, change: Change| {
        out.push(Mutation {
            name: name.into(),
            item,
            change,
        });
    };
    let msr_value = |index: u32, value: u64| -> Change {
        Box::new(move |m| {
            if let Some(set) = vp(m).and_then(|v| v.msrs.as_mut()) {
                set.set(index, value);
            }
        })
    };
    add("saved msr", Item::Msr(msr::STAR), msr_value(msr::STAR, 99));
    add("unlisted msr", Item::Msr(0x1234), msr_value(0x1234, 99));
    add("unsaved msr", Item::Msr(PRED_CMD), msr_value(PRED_CMD, 99));
    add(
        "conflicting efer msr",
        Item::Msr(msr::EFER),
        msr_value(msr::EFER, 99),
    );
    add(
        "lapic",
        Item::Lapic,
        Box::new(|m| {
            if let Some(page) = vp(m).and_then(|v| v.lapic.as_mut()) {
                page.set_reg(0x80, 0x20);
            }
        }),
    );
    add(
        "xsave",
        Item::Xsave,
        Box::new(|m| {
            if let Some(area) = vp(m).and_then(|v| v.xsave.as_mut()) {
                area[0] = 0x7F;
            }
        }),
    );
    add(
        "blob",
        Item::Blob(9),
        Box::new(|m| {
            if let Some(blob) = vp(m).and_then(|v| v.blobs.first_mut()) {
                blob.bytes[0] = 0x7F;
            }
        }),
    );
    add(
        "section",
        Item::Section(100),
        Box::new(|m| {
            if let Some(s) = m.state.sections.first_mut() {
                s.body[0] = 0x7F;
            }
        }),
    );
    add(
        "minor version",
        Item::MinorVersion,
        Box::new(|m| m.state.minor = 3),
    );
    chipset_mutations(&mut out);
    out
}

fn chipset_mutations(out: &mut Vec<Mutation>) {
    let mut add = |name: &str, item, change: Change| {
        out.push(Mutation {
            name: name.into(),
            item,
            change,
        });
    };
    let io = |f: fn(&mut IoApic)| -> Change {
        Box::new(move |m| {
            if let Some(x) = &mut m.ioapic {
                f(x);
            }
        })
    };
    add("ioapic.select", Item::IoApic, io(|x| x.select = 1));
    add("ioapic.id", Item::IoApic, io(|x| x.id = 1));
    add("ioapic.version", Item::IoApic, io(|x| x.version = 1));
    add(
        "ioapic.arbitration",
        Item::IoApic,
        io(|x| x.arbitration = 1),
    );
    add(
        "ioapic.redirection",
        Item::IoApic,
        io(|x| x.redirection[23] = RedirectionEntry(5)),
    );
    add("ioapic.irr", Item::IoApic, io(|x| x.irr = 1));
    add(
        "pic master",
        Item::PicMaster,
        Box::new(|m| {
            if let Some(p) = &mut m.pic_master {
                p.imr = 0xFF;
            }
        }),
    );
    add(
        "pic slave",
        Item::PicSlave,
        Box::new(|m| {
            if let Some(p) = &mut m.pic_slave {
                p.irr = 1;
            }
        }),
    );
    add(
        "pit",
        Item::Pit,
        Box::new(|m| {
            if let Some(p) = &mut m.pit {
                p[2].access = Access::Low;
            }
        }),
    );
    add(
        "rtc",
        Item::Rtc,
        Box::new(|m| {
            if let Some(r) = &mut m.rtc {
                r.bank[100] = 1;
            }
        }),
    );
}

/// Every mutation survives the round trip or is named; returns the names of those that did not survive.
fn survivors_or_named(target: Target) -> Vec<String> {
    let base = baseline();
    let base_run = run(&base, target);
    let base_back = read_back(&base_run);
    let mut not_survived = Vec::new();
    for m in mutations() {
        let mut changed = base.clone();
        (m.change)(&mut changed);
        let c = run(&changed, target);
        let back = read_back(&c);
        let mut expected = base_back.clone();
        (m.change)(&mut expected);
        if back != base_back && back == expected {
            continue;
        }
        assert!(lost(&c, m.item), "{target:?} {}: {:?}", m.name, c.report);
        // A part given with its bytes must show the new ones.
        if c.report
            .lost()
            .any(|l| l.item == m.item && !l.bytes.is_empty())
        {
            assert_ne!(c.report, base_run.report, "{target:?} {}", m.name);
        }
        not_survived.push(m.name);
    }
    not_survived
}

#[test]
fn mkstate_keeps_or_names_every_field() {
    let names = survivors_or_named(Target::Mkstate);
    assert_eq!(
        names,
        [
            "ioapic.select",
            "ioapic.id",
            "ioapic.version",
            "ioapic.arbitration",
            "ioapic.redirection",
            "ioapic.irr",
            "pic master",
            "pic slave",
            "pit",
            "rtc",
        ]
    );
}

#[test]
fn whp_keeps_or_names_every_field() {
    let names = survivors_or_named(Target::Whp);
    let registers: Vec<&String> = names.iter().filter(|n| n.starts_with("segment.")).collect();
    // Only the unusable bit has no place in a WHP segment register.
    assert_eq!(registers.len(), 8, "{registers:?}");
    assert!(registers.iter().all(|n| n.starts_with("segment.unusable")));
    for kept in ["gpr 0", "rip 0", "efer 0", "table.limit 1", "saved msr"] {
        assert!(!names.iter().any(|n| n == kept), "{kept}");
    }
}

#[test]
fn every_msr_of_the_input_is_written_or_named() {
    let base = baseline();
    for target in [Target::Mkstate, Target::Whp] {
        let c = run(&base, target);
        let back = read_back(&c);
        for e in base.state.vps[0].msrs.as_ref().expect("msrs").entries() {
            let kept = back.state.vps[0]
                .msrs
                .as_ref()
                .is_some_and(|s| s.get(e.index) == Some(e.value));
            assert!(kept || lost(&c, Item::Msr(e.index)), "{target:?} {e:?}");
        }
    }
}

#[test]
fn a_processor_without_a_register_file_is_not_half_written() {
    let mut m = baseline();
    vp(&mut m).expect("vp").registers = None;
    let c = run(&m, Target::Whp);
    assert_eq!(c.output, Output::Whp(Vec::new()));
    assert!(lost(&c, Item::Msr(msr::STAR)));
    assert!(c.report.entries.iter().any(|e| e.item == Item::Registers));

    m.state.vps[0] = VpState::default();
    for target in [Target::Mkstate, Target::Whp] {
        assert!(lost(&run(&m, target), Item::VirtualProcessor), "{target:?}");
    }
}

#[test]
fn a_target_without_a_writer_is_unsupported() {
    let source = Source::Machine(Box::new(baseline()));
    for target in [Target::Kvm, Target::Xen, Target::Qemu, Target::HypervVmrs] {
        let got = convert(&source, target, &limits());
        assert!(
            matches!(got, Err(ConvertError::Unsupported { target: t, .. }) if t == target),
            "{got:?}"
        );
    }
}

#[test]
fn limits_are_applied() {
    for small in [
        Limits {
            max_count: 0,
            ..limits()
        },
        Limits {
            max_total_alloc: 16,
            ..limits()
        },
    ] {
        let source = Source::Machine(Box::new(baseline()));
        let got = convert(&source, Target::Whp, &small);
        assert!(
            matches!(got, Err(ConvertError::Input(Error::Limit { .. }))),
            "{got:?}"
        );
    }
}

fn whp_source() -> ImportSource {
    let vp = baseline().state.vps.remove(0);
    ImportSource {
        properties: PartitionProperties {
            processor_count: Some(1),
            processor_features: Some(vec![1]),
            xsave_features: Some(2),
            synthetic_features: Some(vec![3]),
            apic_mode: Some(ApicMode::XApic),
            cpuid_results: vec![CpuidResult::default()],
            other: vec![(0x77, vec![4])],
        },
        late_properties: vec![(2, vec![5])],
        vps: vec![VpImport {
            index: 0,
            registers: VpRegisters {
                registers: vp.registers.expect("registers"),
                msrs: MsrSet::new(),
                kept: vec![(RegisterName(0x1000), [6; 16])],
            },
            states: StateType::ALL.iter().map(|&t| (t, vec![7])).collect(),
        }],
        memory: vec![GpaRange {
            gpa: 0x1000,
            size: 0x2000,
            flags: 7,
        }],
    }
}

#[test]
fn whp_source_names_everything_the_model_cannot_hold() {
    let source = Source::Whp(Box::new(whp_source()));
    let c = convert(&source, Target::Mkstate, &limits()).expect("convert");
    let mut items = vec![
        Item::WhpRegister(0x1000),
        Item::MemoryRange(0x1000),
        Item::WhpProperty(0x77),
        Item::WhpProperty(2),
    ];
    items.extend(StateType::ALL.iter().map(|t| Item::WhpState(t.code())));
    // Features, xsave features, synthetic features, APIC mode and CPUID results.
    items.extend([0x100A, 0x1006, 0x100C, 0x1005, 0x1004].map(Item::WhpProperty));
    for item in items {
        assert!(lost(&c, item), "{item:?}");
    }
    let kept = c
        .report
        .lost()
        .find(|l| l.item == Item::WhpRegister(0x1000));
    assert_eq!(kept.expect("kept").bytes, [6; 16]);
    // The count agrees with the processors, so it is held.
    assert!(!lost(&c, Item::WhpProperty(0x1FFF)));
    assert_eq!(read_back(&c).state.vps, c.machine.state.vps);
    assert_eq!(c.report.assumptions.len(), 1);
}

#[test]
fn a_repeated_processor_is_refused() {
    let mut s = whp_source();
    s.vps.push(s.vps[0].clone());
    let got = convert(&Source::Whp(Box::new(s)), Target::Mkstate, &limits());
    assert!(matches!(got, Err(ConvertError::Input(_))), "{got:?}");
}

/// The bytes of each KVM structure, zero except for the counts and the few values the readers need.
fn kvm_buffers() -> Vec<(&'static str, Vec<u8>)> {
    let mut msrs = vec![0; 8 + 16];
    msrs[0] = 1;
    msrs[8..12].copy_from_slice(&msr::STAR.to_le_bytes());
    let mut xcrs = vec![0; 392];
    xcrs[0] = 1;
    let mut cpuid = vec![0; 8 + 40];
    cpuid[0] = 1;
    let chip = |id: u8| {
        let mut b = vec![0; 520];
        b[0] = id;
        b
    };
    // A count of 0 and one of 65536 are the same to the model, so the flips start elsewhere.
    let mut pit = vec![0; 112];
    for channel in 0..3 {
        pit[channel * 24 + 1] = 1;
        pit[channel * 24 + 12] = 3;
    }
    vec![
        ("regs", vec![0; 144]),
        ("sregs", vec![0; 312]),
        ("sregs2", vec![0; 320]),
        ("debugregs", vec![0; 128]),
        ("msrs", msrs),
        ("lapic", vec![0; 1024]),
        ("xsave", vec![0; 4096]),
        ("xcrs", xcrs),
        ("fpu", vec![0; 416]),
        ("events", vec![0; 64]),
        ("mp_state", vec![0; 4]),
        ("cpuid", cpuid),
        ("pic master", chip(0)),
        ("pic slave", chip(1)),
        ("ioapic", chip(2)),
        ("pit", pit),
    ]
}

fn kvm_source(b: &[(&str, Vec<u8>)]) -> machinekit_core::Result<KvmSource> {
    let l = limits();
    let get = |name: &str| {
        let found = b.iter().find(|(n, _)| *n == name);
        found.expect("buffer").1.as_slice()
    };
    Ok(KvmSource {
        vcpus: vec![KvmVcpu {
            index: 0,
            state: Vcpu {
                regs: Some(Regs::decode(get("regs"), &l)?),
                sregs: Some(Sregs::decode(get("sregs"), &l)?),
                sregs2: Some(Sregs2::decode(get("sregs2"), &l)?),
                debugregs: Some(DebugRegs::decode(get("debugregs"), &l)?),
                msrs: Some(Msrs::decode(get("msrs"), &l)?),
                lapic: Some(Lapic::decode(get("lapic"), &l)?),
                xsave: Some(Xsave::decode(get("xsave"), &l)?),
                xcrs: Some(Xcrs::decode(get("xcrs"), &l)?),
                fpu: Some(Fpu::decode(get("fpu"), &l)?),
                events: Some(Events::decode(get("events"), &l)?),
                mp_state: Some(MpState::decode(get("mp_state"), &l)?),
            },
            cpuid: Some(Cpuid::decode(get("cpuid"), &l)?),
        }],
        irqchips: ["pic master", "pic slave", "ioapic"]
            .iter()
            .map(|n| Irqchip::decode(get(n), &l))
            .collect::<machinekit_core::Result<_>>()?,
        pit: Some(PitState::decode(get("pit"), &l)?),
    })
}

#[test]
fn no_byte_of_a_kvm_structure_is_dropped_silently() {
    let buffers = kvm_buffers();
    let convert_it = |b: &[(&str, Vec<u8>)]| {
        let source = Source::Kvm(Box::new(kvm_source(b).ok()?));
        convert(&source, Target::Mkstate, &limits()).ok()
    };
    let base = convert_it(&buffers).expect("baseline");
    let mut silent = Vec::new();
    let mut checked = 0;
    for (i, (name, bytes)) in buffers.iter().enumerate() {
        for at in 0..bytes.len() {
            let mut changed = buffers.clone();
            changed[i].1[at] ^= 1;
            let Some(c) = convert_it(&changed) else {
                continue;
            };
            checked += 1;
            if c == base {
                silent.push((*name, at));
            }
        }
    }
    assert!(checked > 7000, "{checked}");
    assert_eq!(silent, []);
}

#[test]
fn kvm_to_whp_and_the_chipset() {
    let source = Source::Kvm(Box::new(kvm_source(&kvm_buffers()).expect("source")));
    let c = convert(&source, Target::Whp, &limits()).expect("convert");
    for item in [
        Item::Lapic,
        Item::Xsave,
        Item::IoApic,
        Item::PicMaster,
        Item::PicSlave,
        Item::Pit,
        field("fpu", 0),
        field("mp_state", 0),
    ] {
        assert!(lost(&c, item), "{item:?}");
    }
    // Entries of the two PICs are told apart.
    for chip in [0, 1] {
        assert!(c.report.entries.iter().any(|e| e.stage == Stage::Source
            && e.at == At::Machine
            && e.item == field("pic.elcr", chip)
            && e.kind == LossKind::NoHome));
    }
    assert_eq!(read_back(&c).state.vps.len(), 1);
}

fn page_state() -> Vec<u8> {
    // No message type, so no slot claims a payload size.
    let mut page = vec![0; 4096];
    page[300] = 0x5A;
    page
}

fn xsave_state() -> Vec<u8> {
    let mut area = vec![0; 576];
    area[0] = 0x7F;
    area[512] = 3;
    area
}

#[test]
fn whp_blobs_with_a_layout_are_carried() {
    let mut s = whp_source();
    s.vps[0].states = vec![
        (StateType::XsaveState, xsave_state()),
        (StateType::SynicEventFlagPage, page_state()),
        (StateType::SynicMessagePage, page_state()),
        (StateType::InterruptControllerState2, vec![9; 1024]),
    ];
    let c = convert(&Source::Whp(Box::new(s)), Target::Mkstate, &limits()).expect("convert");
    let vp = read_back(&c).state.vps.remove(0);
    assert_eq!(vp.xsave, Some(xsave_state()));
    let kinds: Vec<u32> = vp.blobs.iter().map(|b| b.kind).collect();
    assert_eq!(kinds, [3, 4]);
    assert!(vp.blobs.iter().all(|b| b.bytes == page_state()));
    for kind in [
        StateType::XsaveState,
        StateType::SynicMessagePage,
        StateType::SynicEventFlagPage,
    ] {
        let item = Item::WhpState(kind.code());
        assert!(!lost(&c, item), "{kind:?}");
        assert!(
            c.report
                .entries
                .iter()
                .any(|e| e.item == item && e.kind == LossKind::Assumed),
            "{kind:?}"
        );
    }
    let apic = Item::WhpState(StateType::InterruptControllerState2.code());
    let kept = c.report.lost().find(|l| l.item == apic).expect("reported");
    assert_eq!((kept.kind, kept.bytes.len()), (LossKind::NoLayout, 1024));
    // Register names, the pages and the XSAVE area.
    assert_eq!(c.report.assumptions.len(), 3);
}

#[test]
fn no_byte_of_a_whp_blob_is_dropped_silently() {
    let states = [
        (StateType::XsaveState, xsave_state()),
        (StateType::SynicMessagePage, page_state()),
        (StateType::SynicEventFlagPage, page_state()),
    ];
    let convert_it = |kind, bytes: Vec<u8>| {
        let mut s = whp_source();
        s.vps[0].states = vec![(kind, bytes)];
        convert(&Source::Whp(Box::new(s)), Target::Mkstate, &limits()).expect("convert")
    };
    for (kind, bytes) in states {
        let base = convert_it(kind, bytes.clone());
        for at in (0..bytes.len()).step_by(7).chain(512..576) {
            let mut changed = bytes.clone();
            changed[at] ^= 1;
            assert!(convert_it(kind, changed) != base, "{kind:?} {at}");
        }
    }
}

#[test]
fn a_blob_given_twice_is_accounted_for() {
    let mut s = whp_source();
    let mut other = page_state();
    other[0] = 1;
    s.vps[0].states = [page_state(), page_state(), other.clone()]
        .map(|b| (StateType::SynicMessagePage, b))
        .to_vec();
    let c = convert(&Source::Whp(Box::new(s)), Target::Mkstate, &limits()).expect("convert");
    let item = Item::WhpState(0);
    let kinds: Vec<LossKind> = c
        .report
        .entries
        .iter()
        .filter(|e| e.item == item)
        .map(|e| e.kind)
        .collect();
    assert_eq!(
        kinds,
        [LossKind::Assumed, LossKind::Folded, LossKind::Conflict]
    );
}

#[test]
fn what_a_kvm_input_lacks_is_reported() {
    let source = Source::Kvm(Box::new(KvmSource {
        vcpus: vec![KvmVcpu::default()],
        ..KvmSource::default()
    }));
    let c = convert(&source, Target::Mkstate, &limits()).expect("convert");
    let absent = |at: At, item: Item| {
        c.report
            .entries
            .iter()
            .any(|e| e.at == at && e.item == item && e.kind == LossKind::NotSupplied)
    };
    for name in [
        "regs",
        "sregs",
        "debugregs",
        "msrs",
        "lapic",
        "xsave",
        "xcrs",
        "fpu",
        "events",
        "mp_state",
        "cpuid",
    ] {
        assert!(absent(At::Vp(0), field(name, 0)), "{name}");
    }
    for item in [Item::PicMaster, Item::PicSlave, Item::IoApic, Item::Pit] {
        assert!(absent(At::Machine, item), "{item:?}");
    }
    // Nothing is reported absent from a full input. The chip readers still name model fields KVM has no value for.
    let full = Source::Kvm(Box::new(kvm_source(&kvm_buffers()).expect("source")));
    let c = convert(&full, Target::Mkstate, &limits()).expect("convert");
    let whole: Vec<_> = c
        .report
        .entries
        .iter()
        .filter(|e| e.kind == LossKind::NotSupplied)
        .filter(|e| e.at != At::Machine || !matches!(e.item, Item::Field { .. }))
        .collect();
    assert!(whole.is_empty(), "{whole:?}");
}

#[test]
fn a_repeated_identical_msr_is_not_lost() {
    let mut m = baseline();
    let mut msrs = MsrSet::new();
    msrs.push(msr::STAR, 11);
    msrs.push(msr::STAR, 11);
    msrs.push(msr::STAR, 12);
    msrs.push(0x1234, 5);
    msrs.push(0x1234, 5);
    m.state.vps[0].msrs = Some(msrs);
    let c = run(&m, Target::Whp);
    let of = |index| -> Vec<LossKind> {
        c.report
            .entries
            .iter()
            .filter(|e| e.item == Item::Msr(index))
            .map(|e| e.kind)
            .collect()
    };
    assert_eq!(of(msr::STAR), [LossKind::Folded, LossKind::Conflict]);
    // Unlisted, so never written: both are lost.
    assert_eq!(of(0x1234), [LossKind::NotState, LossKind::NotState]);
}

#[test]
fn a_very_long_msr_list_is_handled_in_one_pass() {
    let mut m = baseline();
    let mut msrs = MsrSet::new();
    for index in 0..300_000u32 {
        msrs.push(0x1000_0000 + index, 1);
    }
    m.state.vps[0].msrs = Some(msrs);
    let started = std::time::Instant::now();
    let c = run(&m, Target::Whp);
    // A lookup by scanning makes 4.5e10 comparisons here; one pass takes well under a second.
    assert!(started.elapsed().as_secs() < 30, "{:?}", started.elapsed());
    assert_eq!(
        c.report
            .lost()
            .filter(|l| matches!(l.item, Item::Msr(_)))
            .count(),
        300_000
    );
}

#[test]
fn limits_cover_the_whole_input_before_any_of_it_is_read() {
    // Each processor is within the limit and the sum is not. The repeated index would be refused by the reader,
    // so a limit error shows the sum was taken first.
    let mut s = whp_source();
    s.vps[0].states = vec![(StateType::NestedState, vec![0; 100_000])];
    s.vps = vec![s.vps[0].clone(); 4];
    let small = Limits {
        max_total_alloc: 300_000,
        ..limits()
    };
    let got = convert(&Source::Whp(Box::new(s)), Target::Mkstate, &small);
    assert!(
        matches!(
            got,
            Err(ConvertError::Input(Error::Limit {
                limit: "max_total_alloc",
                ..
            }))
        ),
        "{got:?}"
    );

    let mut vcpu = KvmVcpu::default();
    vcpu.state.xsave = Some(Xsave::decode(&[0; 4096], &limits()).expect("xsave"));
    let vcpus = (0..4).map(|index| KvmVcpu {
        index,
        ..vcpu.clone()
    });
    let source = Source::Kvm(Box::new(KvmSource {
        vcpus: vcpus.chain([vcpu.clone()]).collect(),
        ..KvmSource::default()
    }));
    let small = Limits {
        max_total_alloc: 12_000,
        ..limits()
    };
    let got = convert(&source, Target::Mkstate, &small);
    assert!(
        matches!(got, Err(ConvertError::Input(Error::Limit { .. }))),
        "{got:?}"
    );
}

#[test]
fn a_segment_index_means_one_register_on_both_sides() {
    let mut b = kvm_buffers();
    // `kvm_sregs` starts with CS; 24 bytes a segment, `present` at 15.
    for (name, bytes) in &mut b {
        if *name == "sregs" || *name == "sregs2" {
            bytes[15] = 2;
        }
    }
    let source = Source::Kvm(Box::new(kvm_source(&b).expect("source")));
    let c = convert(&source, Target::Mkstate, &limits()).expect("convert");
    let entry = c
        .report
        .entries
        .iter()
        .find(|e| {
            matches!(
                e.item,
                Item::Field {
                    name: "segment.present",
                    ..
                }
            )
        })
        .expect("reported");
    // The index the target side uses for CS: es cs ss ds fs gs ldtr tr.
    assert_eq!(entry.item, field("segment.present", 1));
}
