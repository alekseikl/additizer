//! Phase curves ([`rel_segments::RelSegments`]) and curves in seconds ([`time_segments::TimeSegments`]).

mod curve;
mod region_out;
pub mod rel_segments;
pub mod time_segments;

pub use curve::{Curve, CurveParam, render_segment};
pub use region_out::SpanOut;
