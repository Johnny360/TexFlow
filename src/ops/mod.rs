//! Image operations. Everything here is plain functions over `image` buffers, with no UI code,
//! so it can be tested and reused (e.g. by a future command-line tool).

pub mod adjust;
pub mod alpha;
pub mod atlas;
pub mod channels;
pub mod paint;
pub mod seamless;
pub mod transform;
