//! The transformation engine: the 17 operations of docs/04 §2.11 with the
//! semantics of docs/21.
//!
//! | Module | Contract |
//! | --- | --- |
//! | [`biguint`] | arbitrary-precision unsigned integers for §0.5.1 |
//! | [`decimal`] | exact decimals, rounding and the binary64 → decimal algorithm |
//! | [`text`] | the pinned whitespace set, `trim` and the `cast → text` forms |
//! | [`initial`] | the implicit RAW → INTERP conversion of §0.2 |
//! | [`regex_dialect`] | the closed regular-expression subset of §0.4 and its translator |
//! | [`ops`] | the operations, their parameters and their declared losses |
//! | [`seed`] | the compact `crucible.rulepack_seed.v1` a template may carry, expanded into a rulepack |

pub mod biguint;
pub mod decimal;
pub mod initial;
pub mod ops;
pub mod regex_dialect;
pub mod rulepack;
pub mod seed;
pub mod text;

pub use decimal::{Decimal, Rounding};
pub use initial::{initial_value, Initial};
pub use text::{text_of, NoText, Side};
