//! The plan of GATE 2 (`crucible.plan.v1`, docs/20 §2) and its compilation
//! (docs/04 §2.8).
//!
//! | Module | Contract |
//! | --- | --- |
//! | [`model`] | the document, its two hashes and its JSON form |
//! | [`compile`] | the self-consistency checks of docs/04 §2.8 and the compiled form GATE 3 consumes |

pub mod compile;
pub mod contract;
pub mod model;
pub mod view;

pub use compile::{compile, Approvals, CompileError, CompiledColumn, CompiledPair, CompiledPlan};
pub use contract::{
    AllowedValue, ContractField, ContractObject, ContractView, FieldType, LoadMode,
};
pub use model::{
    Dropped, Idempotency, IdempotencyMode, LossyOp, Mapping, MappingForm, Plan, PlanInputs,
    PlanObject, PlanPair, PlanSource, Predicted, SequenceRule, Structure, StructureComponent,
    TemplateRef, UnionDedupe,
};
