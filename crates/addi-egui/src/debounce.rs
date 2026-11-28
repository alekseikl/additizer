use std::time::Duration;

use egui::{Context, Id};

#[cfg(test)]
mod tests;

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Debounce {
    delay: f64,
}

impl Debounce {
    /// Fires once `delay` passed without a change.
    pub(crate) fn new(delay: Duration) -> Self {
        Self {
            delay: delay.as_secs_f64(),
        }
    }

    /// A change is waiting out `delay`.
    pub(crate) fn is_pending(&self, ctx: &Context, id: Id) -> bool {
        ctx.data(|d| d.get_temp::<f64>(Self::key(id)).is_some())
    }

    /// `true` once `delay` passed since the last `changed` pass.
    pub(crate) fn update(&self, ctx: &Context, id: Id, changed: bool) -> bool {
        let key = Self::key(id);
        let now = ctx.input(|i| i.time);
        if changed {
            ctx.data_mut(|d| d.insert_temp(key, now));
        }
        let Some(last) = ctx.data(|d| d.get_temp::<f64>(key)) else {
            return false;
        };
        let left = last + self.delay - now;
        if left <= 0.0 {
            ctx.data_mut(|d| d.remove::<f64>(key));
            true
        } else {
            ctx.request_repaint_after(repaint_delay(left));
            false
        }
    }

    fn key(id: Id) -> Id {
        id.with("debounce")
    }
}

fn repaint_delay(secs: f64) -> Duration {
    Duration::try_from_secs_f64(secs).unwrap_or(if secs > 0.0 {
        Duration::MAX
    } else {
        Duration::ZERO
    })
}
