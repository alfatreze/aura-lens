// D-029: keep the portable, independently maintained Lens manifest types
// interoperable with the exact upstream Tau snapshot used by this build.
use tau_engine::target_pack::{HardwarePackManifest, StackPackManifest};

#[test]
fn lens_manifests_round_trip_through_omega() {
    for pack in aura_lens_core::pack::builtin_packs() {
        let hardware = serde_json::to_value(pack.hardware).unwrap();
        let stack = serde_json::to_value(pack.stack).unwrap();
        let omega_hw: HardwarePackManifest = serde_json::from_value(hardware.clone()).unwrap();
        let omega_stack: StackPackManifest = serde_json::from_value(stack.clone()).unwrap();
        assert_eq!(hardware, serde_json::to_value(omega_hw).unwrap());
        assert_eq!(stack, serde_json::to_value(omega_stack).unwrap());
    }
}
