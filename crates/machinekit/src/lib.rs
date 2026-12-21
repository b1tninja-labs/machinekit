//! Read-only parser, inspector, validator and converter for VM machine state (Hyper-V saved state and checkpoints, WHP partition state) for handing a VM between vmms and a user-mode WHP worker

/// The name of this crate, as Cargo knows it.
#[must_use]
pub const fn name() -> &'static str {
    env!("CARGO_PKG_NAME")
}

#[cfg(test)]
mod tests {
    #[test]
    fn name_is_the_package_name() {
        assert_eq!(super::name(), "machinekit");
    }
}
