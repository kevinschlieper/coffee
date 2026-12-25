//! Initialize the supplied graph in place. Other entry points here
//! belong only to host comparison fixtures.
#[unsafe(no_mangle)]
pub(super) extern "C" fn coffee_display_graph_clear(
    out: &mut core::mem::MaybeUninit<crate::snapshots::Graph>,
) {
    // SAFETY: graph storage is entirely byte arrays. Accept uninitialized
    // C destinations as well as an existing frame.
    let graph = unsafe {
        out.as_mut_ptr().write_bytes(0, 1);
        out.assume_init_mut()
    };
    graph.clear();
}

#[cfg(not(target_arch = "xtensa"))]
mod host {
    use crate::display::{calendar, graph, model};
    use crate::snapshots::{Frame, Live, Model, Observation, Request};
    #[unsafe(no_mangle)]
    pub(super) extern "C" fn coffee_display_model_init(out: &mut core::mem::MaybeUninit<Model>) {
        // SAFETY: all fields are numeric storage. Initialize directly in the
        // caller's block so the display task never stacks a complete model.
        let model = unsafe {
            out.as_mut_ptr().write_bytes(0, 1);
            out.assume_init_mut()
        };
        model::initialize(model);
    }

    #[unsafe(no_mangle)]
    extern "C" fn coffee_display_shot_observation(
        o: &mut Observation,
        request: &Request,
        shot: &Live,
    ) -> bool {
        model::shot_observation(o, request, shot)
    }

    #[unsafe(no_mangle)]
    extern "C" fn coffee_display_model_shot_review(m: &mut Model, shot: &Live) {
        model::review(m, shot)
    }

    #[unsafe(no_mangle)]
    extern "C" fn coffee_display_model_observe(m: &mut Model, o: &Observation) {
        model::observe(m, o)
    }

    #[unsafe(no_mangle)]
    extern "C" fn coffee_display_update(m: &mut Model, o: &Observation, shot: &Live) {
        model::update(m, o, shot)
    }

    #[unsafe(no_mangle)]
    extern "C" fn coffee_display_temperature_three_digits(value: f64) -> bool {
        model::three_digits(value)
    }

    #[unsafe(no_mangle)]
    extern "C" fn coffee_display_graph_extend(frame: &mut Frame, span: u32) {
        graph::extend(frame, span)
    }

    #[unsafe(no_mangle)]
    extern "C" fn coffee_test_allows_sleep(clock: &mut calendar::Schedule, now: i64) -> bool {
        calendar::allows_sleep(clock, &crate::display::settings::sleep(), now)
    }

    #[unsafe(no_mangle)]
    extern "C" fn coffee_display_utc(seconds: i64, text: &mut [u8; 24]) {
        calendar::utc(seconds, text)
    }

    #[unsafe(no_mangle)]
    extern "C" fn coffee_berlin_minute(now: i64) -> i32 {
        calendar::berlin_minute(now)
    }
}
