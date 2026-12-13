//! Phase curves ([`rel_segments::RelSegments`]) and curves in seconds ([`time_segments::TimeSegments`]).

mod curve;
pub mod rel_segments;
mod span_out;
pub mod time_segments;

pub use curve::{Curve, CurveParam, render_segment};
pub use span_out::SpanOut;
