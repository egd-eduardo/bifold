//! Bifold's file management engine.
//!
//! This crate knows nothing about windows, widgets or event loops. Front ends
//! drive it through plain functions and, for anything long-running, a
//! [`job::JobCtl`] that carries progress out and pause/cancel/answers in.

pub mod addons;
pub mod admin;
pub mod archive;
pub mod clock;
pub mod compare;
pub mod criteria;
pub mod disguise;
pub mod error;
pub mod found;
pub mod help;
pub mod history;
pub mod i18n;
pub mod job;
pub mod listing;
pub mod look;
pub mod ops;
pub mod place;
pub mod platform;
pub mod remote;
pub mod search;
pub mod store;
pub mod tools;
pub mod update;
pub mod usage;
pub mod view;

pub use error::{Error, Kind, Result};
