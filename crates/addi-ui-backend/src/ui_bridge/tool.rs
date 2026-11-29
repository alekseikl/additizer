use serde::{Deserialize, Serialize};

/// Point editing, or one paint shape. Clicking the active shape returns to points.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Tool {
    #[default]
    Edit,
    Paint(Pattern),
}

/// Shape stamped into one grid column. High samples sit at the pointer; low samples sit on the bottom.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Pattern {
    Step,
    Half,
    Down,
    Up,
    Tri,
}
