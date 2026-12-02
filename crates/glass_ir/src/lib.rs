//! `glass_ir`: the typed, monomorphized mid-level IR shared by the bytecode VM and (later)
//! the LLVM backend (PROMPT.md §9, ADR-136).
//!
//! * [`types`]: interned concrete types and the runtime type metadata (struct fields, wire
//!   names, defaults, docs, enum variants, invariants) that Show, `==`, hashing, JSON, CSV,
//!   `cli.parse` and property testing read.
//! * [`ir`]: modules, functions, basic blocks, instructions, places, terminators.
//! * [`intrinsic`]: every stdlib primitive, with its arity, effect and type rule.
//! * [`builder`]: the API the AST→IR lowering uses ([`Module::declare_fn`], [`Module::build`],
//!   [`FnBuilder`]).
//! * [`print`]: a textual form for debugging and snapshots (`format!("{module}")`).
//! * [`verify`]: a type checker for IR.
//!
//! The bytecode VM (`glass_vm`) compiles this IR; its crate docs describe how each construct
//! runs.

pub mod builder;
pub mod intrinsic;
pub mod ir;
pub mod print;
pub mod types;
pub mod verify;

pub use builder::{place_type, FnBuilder, FnSig};
pub use intrinsic::{Effect, Intrinsic, IntrinsicInfo};
pub use ir::*;
pub use print::{print_function, print_module, print_module_with, PrintOptions};
pub use types::{
    BuiltinEnum, BuiltinStruct, EnumDef, EnumId, FieldDef, HandleKind, Invariant, StdType, StructDef, StructId, Type,
    TypeId, TypeTable, VariantDef, OPTION_NONE, OPTION_SOME, RESULT_ERR, RESULT_OK,
};
pub use verify::{verify, VerifyError};

pub use glass_diag::{SourceFile, Span};
