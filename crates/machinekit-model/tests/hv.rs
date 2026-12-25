//! ROADMAP M1: partition-wide Hyper-V state.

use machinekit_core::{Error, Limits};
use machinekit_model::hv::{
    CpuidRegs, GuestOsId, HV1_SIGNATURE, HvProblem, HvState, HypervisorCpuid, Privileges,
    ReferenceTscPage,
};
use machinekit_model::msr::{self, MsrSet};

#[test]
fn partition() {
    let mut msrs = MsrSet::new();
    msrs.push(msr::HV_GUEST_OS_ID, 0x8100_0006_0600_1234_u64);
    msrs.push(msr::HV_HYPERCALL, 0x00AB_C003);
    msrs.push(msr::HV_REFERENCE_TSC, 0x00DE_F001);
    let state = HvState::from_msrs(&msrs);
    let id = state.guest_os_id;
    assert!(id.open_source());
    assert_eq!((id.os_type(), id.build()), (1, 0x1234));
    assert_eq!(GuestOsId(0x0001_040A_0000_0000).vendor(), 1);
    assert!(state.hypercall.enabled() && state.hypercall.locked());
    assert_eq!(state.hypercall.gpa(), 0x00AB_C000);
    assert_eq!(state.reference_tsc.gpa(), 0x00DE_F000);
    assert_eq!(state.problems(), []);

    let mut stored = MsrSet::new();
    state.store_msrs(&mut stored);
    assert_eq!(stored, msrs);

    let mut bad = state.clone();
    bad.guest_os_id = GuestOsId(0);
    let mut hv1 = HypervisorCpuid::default();
    hv1.interface.eax = HV1_SIGNATURE;
    bad.cpuid = Some(hv1);
    assert_eq!(
        bad.problems(),
        [
            HvProblem::HypercallWithoutGuestOsId,
            HvProblem::ReferenceTscWithoutPrivilege
        ]
    );
}

#[test]
fn cpuid_leaves() {
    let cpuid = HypervisorCpuid {
        vendor: CpuidRegs {
            eax: 0x4000_0005,
            ebx: 0x7263_694D,
            ecx: 0x666F_736F,
            edx: 0x7648_2074,
        },
        interface: CpuidRegs {
            eax: 0x3123_7648,
            ..CpuidRegs::default()
        },
        version: CpuidRegs {
            eax: 26_100,
            ebx: 0x000A_0001,
            ecx: 2,
            edx: 0x0300_0004,
        },
        features: CpuidRegs {
            eax: 1 << 9,
            ebx: 1 << 4,
            ..CpuidRegs::default()
        },
        recommendations: CpuidRegs::default(),
    };
    assert_eq!(cpuid.max_leaf(), 0x4000_0005);
    assert_eq!(&cpuid.vendor_id(), b"Microsoft Hv");
    assert!(cpuid.is_hv1());
    let v = cpuid.hypervisor_version().expect("Hv#1");
    assert_eq!((v.major, v.minor, v.build), (10, 1, 26_100));
    assert_eq!(
        (v.service_pack, v.service_branch, v.service_number),
        (2, 3, 4)
    );
    let privileges = cpuid.privileges().unwrap();
    assert!(privileges.has(Privileges::REFERENCE_TSC));
    assert!(privileges.has(Privileges::POST_MESSAGES));
    assert!(!privileges.has(Privileges::SIGNAL_EVENTS));
    assert!(!privileges.has(64));
}

#[test]
fn reference_tsc_page() {
    let limits = Limits::default();
    let mut bytes = vec![0; 4097];
    bytes[0] = 7;
    bytes[8..16].copy_from_slice(&(1_u64 << 63).to_le_bytes());
    bytes[16..24].copy_from_slice(&(-10_i64).to_le_bytes());
    let page = ReferenceTscPage::from_bytes(&bytes[..4096], &limits).unwrap();
    assert_eq!(page.sequence(), 7);
    assert_eq!(page.reference_time(1000), Some(490));
    assert_eq!(page.as_bytes().as_slice(), &bytes[..4096]);

    bytes[0] = 0;
    let off = ReferenceTscPage::from_bytes(&bytes[..4096], &limits).unwrap();
    assert_eq!(off.reference_time(1000), None);

    for len in 0..4096 {
        assert!(matches!(
            ReferenceTscPage::from_bytes(&bytes[..len], &limits),
            Err(Error::Truncated { .. })
        ));
    }
    assert!(ReferenceTscPage::from_bytes(&bytes, &limits).is_err());
}

#[test]
fn the_guest_os_id_is_stored_before_the_hypercall_msr() {
    let state = HvState {
        guest_os_id: GuestOsId(1),
        hypercall: machinekit_model::hv::HypercallMsr(0x1001),
        ..HvState::default()
    };
    // A set that already lists the registers, the hypercall MSR first.
    let mut msrs = MsrSet::new();
    msrs.push(msr::HV_HYPERCALL, 0);
    msrs.push(msr::HV_GUEST_OS_ID, 0);
    state.store_msrs(&mut msrs);
    let at = |index| msrs.entries().iter().position(|e| e.index == index);
    assert!(at(msr::HV_GUEST_OS_ID) < at(msr::HV_HYPERCALL));
    assert_eq!(HvState::from_msrs(&msrs), state);
}

#[test]
fn another_interface_has_no_hyper_v_privileges() {
    let mut cpuid = HypervisorCpuid::default();
    // Not `Hv#1`, so the leaves from 0x40000002 on mean something else.
    cpuid.interface.eax = 0x0100_7AFB;
    let state = HvState {
        reference_tsc: machinekit_model::synic::PageRegister(0x1001),
        cpuid: Some(cpuid),
        ..HvState::default()
    };
    assert_eq!(state.problems(), []);
}
