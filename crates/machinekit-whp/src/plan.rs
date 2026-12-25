//! The ordered set operations an importer performs. Nothing is called here.
//!
//! Sources:
//!
//! - Properties are configured before `WHvSetupPartition`, which creates the partition the other calls use:
//!   `msdocs:whp-whvsetuppartition`; the four that may change later: `msdocs:whp-whvsetpartitionproperty`.
//! - No virtual processor may run while time is suspended; it resumes on `WHvResumePartitionTime`:
//!   `msdocs:whp-whvsuspendpartitiontime`, `msdocs:whp-whvresumepartitiontime`.
//! - A set needs a buffer of exactly the state's size: `msdocs:whp-whvsetvirtualprocessorstate`
//!   ([`crate::statetypes::check_set_size`], which the executor applies to the destination's size).
//! - A mapping replaces earlier mappings of the same pages: `msdocs:whp-whvmapgparange`.
//!
//! `TscDeadline` is set on its own, after the state blobs: the local APIC timer mode is part of the interrupt
//! controller state, a processor ignores a write to `IA32_TSC_DEADLINE` outside TSC-deadline mode, and a change
//! into or out of that mode disarms the timer (`sdm` §vol3.13.5.4.1). **Assumption:** WHP register and state
//! writes behave the same way; no page states it.
//!
//! **Unconfirmed:** the order among per-processor operations (registers, then state blobs in code order except
//! that XSAVE and the APIC come first), and that registers, state, memory and time may be done in this order.
//! No page states one.

use crate::props::{self, ApicMode, Blocker, PartitionProperties, TargetProfile, code};
use crate::regmap::{self, Register, VpRegisters};
use crate::statetypes::StateType;
use machinekit_core::{Budget, Error, Limits};
use machinekit_model::msr::MsrValue;
use std::collections::BTreeSet;

const PAGE: u64 = 4096;
/// `IA32_TSC_DEADLINE`.
const TSC_DEADLINE: u32 = 0x6E0;
/// Read, write, execute and track-dirty-pages of `WHV_MAP_GPA_RANGE_FLAGS`.
const MAP_FLAGS: u32 = 0xF;

/// One guest-physical range to back with memory. The executor supplies the host address.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GpaRange {
    /// Guest-physical address.
    pub gpa: u64,
    /// Size in bytes.
    pub size: u64,
    /// `WHV_MAP_GPA_RANGE_FLAGS`.
    pub flags: u32,
}

/// One virtual processor to restore.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct VpImport {
    /// Virtual-processor index.
    pub index: u32,
    /// Registers and MSRs.
    pub registers: VpRegisters,
    /// State blobs as a get returned them.
    pub states: Vec<(StateType, Vec<u8>)>,
}

/// What to import.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ImportSource {
    /// Properties to set before setup.
    pub properties: PartitionProperties,
    /// Properties to set after setup, `(code, buffer)`.
    pub late_properties: Vec<(u32, Vec<u8>)>,
    /// The processors, one for each of the processor count.
    pub vps: Vec<VpImport>,
    /// Guest memory.
    pub memory: Vec<GpaRange>,
}

/// One operation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Step {
    /// `WHvCreatePartition`.
    CreatePartition,
    /// `WHvSetPartitionProperty`.
    SetProperty {
        /// The property code.
        code: u32,
        /// The buffer.
        value: Vec<u8>,
    },
    /// `WHvSetupPartition`.
    SetupPartition,
    /// `WHvSuspendPartitionTime`.
    SuspendTime,
    /// `WHvCreateVirtualProcessor`.
    CreateVp {
        /// The index.
        index: u32,
    },
    /// `WHvSetVirtualProcessorRegisters`.
    SetRegisters {
        /// The processor.
        vp: u32,
        /// Names and values.
        registers: Vec<Register>,
    },
    /// `WHvSetVirtualProcessorState`.
    SetState {
        /// The processor.
        vp: u32,
        /// The category.
        state: StateType,
        /// The bytes.
        blob: Vec<u8>,
    },
    /// `WHvMapGpaRange`.
    MapGpaRange(GpaRange),
    /// `WHvResumePartitionTime`.
    ResumeTime,
}

/// The steps, and what of the source they do not carry.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Plan {
    /// In order.
    pub steps: Vec<Step>,
    /// MSR entries that no step sets, with the processor index.
    pub unexported_msrs: Vec<(u32, MsrValue)>,
    /// Captured properties that no step sets.
    pub unapplied_properties: Vec<u32>,
}

/// Why no plan was made.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PlanError {
    /// The target cannot take the properties; the first blocker is the one to name.
    Blocked(Vec<Blocker>),
    /// The property cannot be set after `WHvSetupPartition`.
    PropertyAfterSetup(u32),
    /// An operation on the partition comes before `WHvSetupPartition`.
    BeforeSetup,
    /// The processors are not exactly indices 0 to count - 1, once each.
    ProcessorSet,
    /// A state type appears twice for one processor, or needs local APIC emulation that is off.
    State(u32, StateType),
    /// A memory range is unaligned, empty, wraps, has unknown flags or overlaps another.
    Memory(GpaRange),
    /// A limit was exceeded, or the registers do not agree with each other.
    Input(Error),
}

impl std::fmt::Display for PlanError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Blocked(b) => write!(f, "target cannot take the partition: {b:?}"),
            Self::PropertyAfterSetup(c) => {
                write!(f, "property {c:#x} cannot be set after WHvSetupPartition")
            }
            Self::BeforeSetup => f.write_str("operation before WHvSetupPartition"),
            Self::ProcessorSet => f.write_str("processors do not match the processor count"),
            Self::State(vp, state) => write!(f, "processor {vp}: {} refused", state.name()),
            Self::Memory(r) => write!(f, "memory range at {:#x} refused", r.gpa),
            Self::Input(e) => e.fmt(f),
        }
    }
}

impl std::error::Error for PlanError {}

/// Check that a list of steps respects setup: only listed properties change after it, and nothing that
/// needs the partition comes before it.
///
/// # Errors
///
/// [`PlanError::PropertyAfterSetup`] or [`PlanError::BeforeSetup`].
pub fn check_order(steps: &[Step]) -> Result<(), PlanError> {
    let mut set_up = false;
    for step in steps {
        match step {
            Step::CreatePartition => {}
            Step::SetupPartition => set_up = true,
            Step::SetProperty { code, .. } => {
                if set_up && !props::settable_after_setup(*code) {
                    return Err(PlanError::PropertyAfterSetup(*code));
                }
            }
            _ if !set_up => return Err(PlanError::BeforeSetup),
            _ => {}
        }
    }
    Ok(())
}

/// XSAVE and the APIC, then the `SynIC` pages and timers, then nested state.
fn state_rank(state: StateType) -> u8 {
    match state {
        StateType::XsaveState => 0,
        StateType::InterruptControllerState2 => 1,
        StateType::SynicMessagePage => 2,
        StateType::SynicEventFlagPage => 3,
        StateType::SynicTimerState => 4,
        StateType::NestedState => 5,
    }
}

fn check_memory(memory: &[GpaRange]) -> Result<Vec<GpaRange>, PlanError> {
    let mut sorted = memory.to_vec();
    sorted.sort_by_key(|r| r.gpa);
    let mut end = 0;
    for &range in &sorted {
        let next = range.gpa.checked_add(range.size);
        let bad = range.size == 0
            || range.gpa % PAGE != 0
            || range.size % PAGE != 0
            || range.flags & !MAP_FLAGS != 0
            || range.gpa < end;
        match next {
            Some(next) if !bad => end = next,
            _ => return Err(PlanError::Memory(range)),
        }
    }
    Ok(sorted)
}

fn within(limit: &'static str, value: usize, max: u64) -> Result<(), PlanError> {
    let value = value as u64;
    if value > max {
        return Err(PlanError::Input(Error::Limit { limit, value, max }));
    }
    Ok(())
}

/// Charges what a plan copies out of `source`, and bounds each of its lists, before any of it is copied.
fn charge_source(source: &ImportSource, limits: &Limits) -> Result<(), PlanError> {
    let mut budget = Budget::new(limits);
    let mut list = |count: usize, bytes_each: usize| {
        within("max_count", count, limits.max_count)?;
        budget
            .charge((count as u64).saturating_mul(bytes_each as u64))
            .map_err(PlanError::Input)
    };
    // Twice each, for the growth of the vectors and for the plan's own copy.
    let p = &source.properties;
    for words in [&p.processor_features, &p.synthetic_features]
        .into_iter()
        .flatten()
    {
        list(words.len(), 2 * size_of::<u64>())?;
    }
    list(p.cpuid_results.len(), 2 * size_of::<props::CpuidResult>())?;
    list(p.other.len(), 2 * size_of::<Step>())?;
    for (_, bytes) in p.other.iter().chain(&source.late_properties) {
        list(bytes.len(), 2)?;
    }
    list(source.late_properties.len(), 2 * size_of::<Step>())?;
    list(source.memory.len(), 2 * size_of::<Step>())?;
    list(source.vps.len(), 4 * size_of::<Step>())?;
    for vp in &source.vps {
        list(vp.registers.msrs.entries().len(), 4 * size_of::<Register>())?;
        list(vp.registers.kept.len(), 2 * size_of::<Register>())?;
        list(vp.states.len(), 2 * size_of::<Step>())?;
    }
    // A blob is bytes, not a collection: `max_count` does not apply.
    for (_, blob) in source.vps.iter().flat_map(|vp| &vp.states) {
        budget.charge(blob.len() as u64).map_err(PlanError::Input)?;
    }
    Ok(())
}

/// Plan an import: properties, setup, processors with their registers and state, memory, then time.
///
/// `ReferenceTime` is not replayed (no page says how it may be set); it is listed in the plan.
///
/// # Errors
///
/// See [`PlanError`].
pub fn plan_import(
    source: &ImportSource,
    target: &TargetProfile,
    limits: &Limits,
) -> Result<Plan, PlanError> {
    charge_source(source, limits)?;
    let blockers = props::check(&source.properties, target);
    if !blockers.is_empty() {
        return Err(PlanError::Blocked(blockers));
    }

    let mut plan = Plan::default();
    plan.steps.push(Step::CreatePartition);
    for (property, value) in source.properties.buffers() {
        if property == code::REFERENCE_TIME {
            plan.unapplied_properties.push(property);
        } else {
            plan.steps.push(Step::SetProperty {
                code: property,
                value,
            });
        }
    }
    plan.steps.push(Step::SetupPartition);
    for (property, value) in &source.late_properties {
        plan.steps.push(Step::SetProperty {
            code: *property,
            value: value.clone(),
        });
    }
    plan.steps.push(Step::SuspendTime);

    let mut vps: Vec<&VpImport> = source.vps.iter().collect();
    vps.sort_by_key(|vp| vp.index);
    let count = source.properties.processor_count.unwrap_or(0);
    if vps.len() as u64 != u64::from(count) || !vps.iter().map(|vp| vp.index).eq(0..count) {
        return Err(PlanError::ProcessorSet);
    }
    let apic_on = matches!(
        source.properties.apic_mode,
        Some(ApicMode::XApic | ApicMode::X2Apic)
    );
    for vp in vps {
        let export = regmap::export(&vp.registers).map_err(PlanError::Input)?;
        plan.unexported_msrs
            .extend(export.unexported.into_iter().map(|m| (vp.index, m)));
        plan.steps.push(Step::CreateVp { index: vp.index });
        let deadline = regmap::name_of(regmap::ModelField::Msr(TSC_DEADLINE));
        let (late, registers): (Vec<_>, Vec<_>) = export
            .registers
            .into_iter()
            .partition(|r| Some(r.0) == deadline);
        plan.steps.push(Step::SetRegisters {
            vp: vp.index,
            registers,
        });
        let mut states: Vec<&(StateType, Vec<u8>)> = vp.states.iter().collect();
        states.sort_by_key(|s| state_rank(s.0));
        let mut seen = BTreeSet::new();
        for (state, blob) in states {
            within("max_alloc", blob.len(), limits.max_alloc)?;
            if !seen.insert(state_rank(*state)) || (state.needs_local_apic_emulation() && !apic_on)
            {
                return Err(PlanError::State(vp.index, *state));
            }
            plan.steps.push(Step::SetState {
                vp: vp.index,
                state: *state,
                blob: blob.clone(),
            });
        }
        if !late.is_empty() {
            plan.steps.push(Step::SetRegisters {
                vp: vp.index,
                registers: late,
            });
        }
    }
    plan.steps.extend(
        check_memory(&source.memory)?
            .into_iter()
            .map(Step::MapGpaRange),
    );
    plan.steps.push(Step::ResumeTime);
    check_order(&plan.steps)?;
    Ok(plan)
}

#[cfg(test)]
mod tests {
    use super::*;
    use machinekit_model::msr;

    fn range(gpa: u64, size: u64) -> GpaRange {
        GpaRange {
            gpa,
            size,
            flags: 7,
        }
    }

    fn source() -> ImportSource {
        let vp = |index| VpImport {
            index,
            states: vec![
                (StateType::SynicTimerState, vec![2]),
                (StateType::InterruptControllerState2, vec![1]),
                (StateType::XsaveState, vec![0]),
            ],
            ..VpImport::default()
        };
        ImportSource {
            properties: PartitionProperties {
                processor_count: Some(2),
                apic_mode: Some(ApicMode::XApic),
                other: vec![(code::REFERENCE_TIME, vec![0; 8])],
                ..PartitionProperties::default()
            },
            late_properties: vec![(code::X64_MSR_EXIT_BITMAP, vec![0; 8])],
            vps: vec![vp(1), vp(0)],
            memory: vec![range(0x10_0000, 0x1000), range(0, 0xA_0000)],
        }
    }

    fn run(source: &ImportSource) -> Result<Plan, PlanError> {
        let target = TargetProfile {
            features: 2,
            ..TargetProfile::default()
        };
        plan_import(source, &target, &Limits::default())
    }

    fn short(step: &Step) -> String {
        match step {
            Step::SetProperty { code, .. } => format!("prop {code:x}"),
            Step::CreateVp { index } => format!("vp {index}"),
            Step::SetRegisters { vp, .. } => format!("regs {vp}"),
            Step::SetState { vp, state, .. } => format!("state {vp} {:x}", state.code()),
            Step::MapGpaRange(r) => format!("map {:x}", r.gpa),
            other => format!("{other:?}"),
        }
    }

    #[test]
    fn every_list_of_the_source_is_bounded() {
        type Grow = fn(&mut ImportSource);
        let few = Limits {
            max_count: 4,
            ..Limits::default()
        };
        let small = Limits {
            max_total_alloc: 4096,
            ..Limits::default()
        };
        let target = TargetProfile::default();
        let lists: [Grow; 6] = [
            |s| s.properties.cpuid_results = vec![props::CpuidResult::default(); 1000],
            |s| s.properties.other = vec![(1, Vec::new()); 1000],
            |s| s.late_properties = vec![(1, Vec::new()); 1000],
            |s| {
                let mut vp = VpImport::default();
                for _ in 0..1000 {
                    vp.registers.msrs.push(1, 0);
                }
                s.vps = vec![vp];
            },
            |s| {
                let mut vp = VpImport::default();
                vp.registers.kept = vec![(crate::regnames::RegisterName(1), [0; 16]); 1000];
                s.vps = vec![vp];
            },
            |s| {
                s.vps = vec![VpImport {
                    states: vec![(StateType::XsaveState, Vec::new()); 1000],
                    ..VpImport::default()
                }];
            },
        ];
        for grow in lists {
            let mut source = ImportSource::default();
            grow(&mut source);
            for (limit, limits) in [("max_count", &few), ("max_total_alloc", &small)] {
                let got = plan_import(&source, &target, limits);
                assert!(
                    matches!(got, Err(PlanError::Input(Error::Limit { limit: l, .. })) if l == limit),
                    "{limit}: {got:?}"
                );
            }
        }
    }

    #[test]
    fn steps_are_in_order() {
        let mut input = source();
        input.vps[0]
            .registers
            .msrs
            .push(msr::APIC_BASE, 0xFEE0_0900);
        input.vps[0].registers.msrs.push(0x1D9, 1);
        let plan = run(&input).unwrap();
        let got: Vec<String> = plan.steps.iter().map(short).collect();
        assert_eq!(
            got,
            [
                "CreatePartition",
                "prop 1fff",
                "prop 1005",
                "SetupPartition",
                "prop 5",
                "SuspendTime",
                "vp 0",
                "regs 0",
                "state 0 1001",
                "state 0 1000",
                "state 0 2",
                "vp 1",
                "regs 1",
                "state 1 1001",
                "state 1 1000",
                "state 1 2",
                "map 0",
                "map 100000",
                "ResumeTime",
            ]
        );
        assert_eq!(plan.unapplied_properties, [code::REFERENCE_TIME]);
        assert_eq!(
            plan.unexported_msrs,
            [(
                1,
                MsrValue {
                    index: 0x1D9,
                    value: 1
                }
            )]
        );
    }

    /// A source with one processor holding `msrs` in that order, planned.
    fn plan_with_msrs(msrs: &[(u32, u64)]) -> Plan {
        let mut input = source();
        // Every register-file register must be present, so they stay at their defaults.
        for &(index, value) in msrs {
            input.vps[1].registers.msrs.push(index, value);
        }
        run(&input).unwrap()
    }

    /// The position of the step that sets an MSR of processor 0, and the position within that step.
    fn set_at(plan: &Plan, msr: u32) -> (usize, usize) {
        let name = regmap::name_of(regmap::ModelField::Msr(msr)).unwrap();
        plan.steps
            .iter()
            .enumerate()
            .find_map(|(step, s)| match s {
                Step::SetRegisters { vp: 0, registers } => registers
                    .iter()
                    .position(|r| r.0 == name)
                    .map(|at| (step, at)),
                _ => None,
            })
            .unwrap()
    }

    #[test]
    fn the_guest_os_id_is_set_before_the_hypercall_msr() {
        // Ascending register code, as a capture by name lists them: the hypercall register is first.
        let plan = plan_with_msrs(&[(msr::HV_HYPERCALL, 0x1001), (msr::HV_GUEST_OS_ID, 1)]);
        assert!(set_at(&plan, msr::HV_GUEST_OS_ID) < set_at(&plan, msr::HV_HYPERCALL));
    }

    #[test]
    fn the_tsc_deadline_is_set_after_the_interrupt_controller() {
        let plan = plan_with_msrs(&[(msr::APIC_BASE, 0xFEE0_0900), (TSC_DEADLINE, 5000)]);
        let apic = plan
            .steps
            .iter()
            .position(|s| {
                matches!(
                    s,
                    Step::SetState {
                        vp: 0,
                        state: StateType::InterruptControllerState2,
                        ..
                    }
                )
            })
            .unwrap();
        assert!(set_at(&plan, TSC_DEADLINE).0 > apic);
        // The APIC mode still comes before the state it selects the format of.
        assert!(set_at(&plan, msr::APIC_BASE).0 < apic);
    }

    #[test]
    fn the_restored_tsc_is_not_shifted_by_tsc_adjust() {
        const ADJUST: u32 = 0x3B;
        let plan = plan_with_msrs(&[(msr::TSC, 1_000_000), (ADJUST, 700)]);
        // `sdm` §vol3.20.17.3: a write to either register moves the other by the same amount.
        let (mut tsc, mut adjust) = (50_u64, 0_u64);
        let mut writes = [
            (set_at(&plan, msr::TSC), false),
            (set_at(&plan, ADJUST), true),
        ];
        writes.sort_unstable();
        for (_, is_adjust) in writes {
            if is_adjust {
                tsc = tsc.wrapping_add(700_u64.wrapping_sub(adjust));
                adjust = 700;
            } else {
                adjust = adjust.wrapping_add(1_000_000_u64.wrapping_sub(tsc));
                tsc = 1_000_000;
            }
        }
        assert_eq!(tsc, 1_000_000);
    }

    #[test]
    fn a_property_fixed_at_setup_cannot_be_set_late() {
        let mut input = source();
        input.late_properties = vec![(code::PROCESSOR_COUNT, vec![2, 0, 0, 0])];
        assert_eq!(
            run(&input),
            Err(PlanError::PropertyAfterSetup(code::PROCESSOR_COUNT))
        );
    }

    #[test]
    fn a_partition_operation_before_setup_is_refused() {
        let steps = [Step::CreatePartition, Step::CreateVp { index: 0 }];
        assert_eq!(check_order(&steps), Err(PlanError::BeforeSetup));
    }

    #[test]
    fn blockers_processors_states_and_memory_are_refused() {
        let blocked = plan_import(&source(), &TargetProfile::default(), &Limits::default());
        assert_eq!(
            blocked,
            Err(PlanError::Blocked(vec![Blocker::LocalApicEmulation]))
        );
        for indices in [[0, 0], [0, 2], [1, 2]] {
            let mut input = source();
            for (vp, index) in input.vps.iter_mut().zip(indices) {
                vp.index = index;
            }
            assert_eq!(run(&input), Err(PlanError::ProcessorSet), "{indices:?}");
        }
        let mut one = source();
        one.vps.pop();
        assert_eq!(run(&one), Err(PlanError::ProcessorSet));

        let mut off = source();
        off.properties.apic_mode = Some(ApicMode::None);
        assert_eq!(
            run(&off),
            Err(PlanError::State(0, StateType::InterruptControllerState2))
        );
        let mut twice = source();
        twice.vps[1].states.push((StateType::XsaveState, vec![]));
        assert_eq!(run(&twice), Err(PlanError::State(0, StateType::XsaveState)));

        for bad in [
            range(0x1000, 0),
            range(0x1001, 0x1000),
            range(0x1000, 0x800),
            range(u64::MAX - 0xFFF, 0x1000),
            range(0x9_F000, 0x2000),
            GpaRange {
                flags: 0x10,
                ..range(0x20_0000, 0x1000)
            },
        ] {
            let mut input = source();
            input.memory.push(bad);
            assert_eq!(run(&input), Err(PlanError::Memory(bad)));
        }
    }
}
