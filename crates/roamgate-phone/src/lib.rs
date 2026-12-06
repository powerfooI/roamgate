//! Phone jobs (docs/ARCHITECTURE.md, Phone jobs): agents install, launch,
//! screenshot and read the logs of apps on the user's phone through the
//! Roamgate Android app, wherever the phone is.
//!
//! - [`apk`]: an APK as the home stores it, its manifest read.
//! - [`axml`]: Android's binary XML, as manifests are compiled.
//! - [`store`]: the devices, the jobs, and every change a job goes through.

pub mod apk;
pub mod axml;
pub mod store;

pub use apk::{Apk, read_apk, sha256_hex};
pub use store::{Device, DeviceHello, Job, JobFile, Kind, Refusal, State, Status};
