/// Why a value was refused, in plain words a visitor can act on.
/// Never contains the value itself (design §11: never echo input).
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("{0}")]
pub struct Invalid(pub &'static str);
