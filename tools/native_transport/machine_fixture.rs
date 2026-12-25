//! Test-only access to the actual boot storage between synchronous steps.
//! A fixture reference must never be used during a machine operation.
use super::*;

macro_rules! view {
    ($name:ident, $field:ident, $ty:ty) => {
        #[unsafe(no_mangle)]
        extern "C" fn $name() -> *mut $ty {
            unsafe { &raw mut (*MACHINE.0.get()).$field }
        }
    };
}
view!(coffee_test_pump, pump, Owner);
view!(coffee_test_status, status, DataPlaneStatus);
view!(coffee_test_machine_snapshot, snapshot, MachineSnapshot);
view!(coffee_test_observations, readings, Observations);
view!(coffee_test_recipes, recipes, Recipes);
