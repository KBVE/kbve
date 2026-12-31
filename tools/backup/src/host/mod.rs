//! A host's copier: cluster volumes pulled onto a wg member with disk to spare,
//! from a scheduled pipeline on that member's runner.

pub mod archive;
pub mod kube;
pub mod mirror;
pub mod objects;
pub mod rbac;
pub mod report;
pub mod run;
