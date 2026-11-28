use std::time::Duration;

use egui::{Context, Id, RawInput};

use super::Debounce;

fn pass(ctx: &Context, time: f64, debounce: Debounce, id: Id, changed: bool) -> bool {
    let mut fired = false;
    ctx.run_pass(
        RawInput {
            time: Some(time),
            ..Default::default()
        },
        |ctx| fired = debounce.update(ctx, id, changed),
    )
    .drop_without_applying_deltas();
    fired
}

#[test]
fn fires_after_delay_and_changed_restarts() {
    const DELAY: Duration = Duration::from_millis(300);
    let d = DELAY.as_secs_f64();
    let ctx = Context::default();
    let id = Id::unique("debounce");
    let debounce = Debounce::new(DELAY);

    assert!(!pass(&ctx, 0.0, debounce, id, true));
    assert!(debounce.is_pending(&ctx, id));
    assert!(!pass(&ctx, d / 2.0, debounce, id, false));
    assert!(!pass(&ctx, d * 0.75, debounce, id, true));
    assert!(
        !pass(&ctx, d * 1.25, debounce, id, false),
        "restarted at 0.75 * delay"
    );
    assert!(pass(&ctx, d * 2.0, debounce, id, false));
    assert!(!debounce.is_pending(&ctx, id));
    assert!(!pass(&ctx, d * 3.0, debounce, id, false), "fires once");
}
