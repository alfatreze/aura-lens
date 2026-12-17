//! Explicit Durability Evidence Ladder and Activity record types (`D-027`).
//!
//! Tracks every card or vault operation across well-defined verification checkpoints
//! (`Planned → Staged → Committed → Flushed → Verified → SafeToEject`, plus `NeedsRecovery`).

use crate::device::DeviceKind;

/// Explicit durability progression for any W1 device operation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "serde", serde(rename_all = "snake_case"))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(export))]
pub enum DurabilityStage {
    #[default]
    Planned,
    Staged,
    Committed,
    Flushed,
    Verified,
    SafeToEject,
    NeedsRecovery,
}

impl DurabilityStage {
    /// Ordered checkpoints on the healthy durability ladder (0..=5).
    pub const LADDER: [DurabilityStage; 6] = [
        DurabilityStage::Planned,
        DurabilityStage::Staged,
        DurabilityStage::Committed,
        DurabilityStage::Flushed,
        DurabilityStage::Verified,
        DurabilityStage::SafeToEject,
    ];

    /// Zero-based ladder position, or `None` when the operation entered `NeedsRecovery`.
    pub fn step_index(self) -> Option<u8> {
        match self {
            DurabilityStage::Planned => Some(0),
            DurabilityStage::Staged => Some(1),
            DurabilityStage::Committed => Some(2),
            DurabilityStage::Flushed => Some(3),
            DurabilityStage::Verified => Some(4),
            DurabilityStage::SafeToEject => Some(5),
            DurabilityStage::NeedsRecovery => None,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            DurabilityStage::Planned => "Planned",
            DurabilityStage::Staged => "Staged",
            DurabilityStage::Committed => "Committed",
            DurabilityStage::Flushed => "Flushed",
            DurabilityStage::Verified => "Verified",
            DurabilityStage::SafeToEject => "Safe to eject",
            DurabilityStage::NeedsRecovery => "Needs recovery",
        }
    }

    /// Returns `true` if transitioning from `self` to `next` obeys monotonic ladder order
    /// or enters/recovers from `NeedsRecovery`.
    pub fn can_advance_to(self, next: DurabilityStage) -> bool {
        if self == next {
            return true;
        }
        if next == DurabilityStage::NeedsRecovery {
            return true;
        }
        if self == DurabilityStage::NeedsRecovery {
            return matches!(next, DurabilityStage::Planned | DurabilityStage::Verified);
        }
        match (self.step_index(), next.step_index()) {
            (Some(a), Some(b)) => b > a,
            _ => false,
        }
    }
}

/// Broad classification of a user-initiated task in the Activity feed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "serde", serde(rename_all = "snake_case"))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(export))]
pub enum ActivityKind {
    #[default]
    LibrarySync,
    CoreInstall,
    CoreUpdate,
    CoreRemove,
    Backup,
    Restore,
    SaveSync,
    RomPatch,
    CardTransfer,
    Recovery,
}

/// Execution lifecycle status paired with `DurabilityStage`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "serde", serde(rename_all = "snake_case"))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(export))]
pub enum ActivityStatus {
    #[default]
    Pending,
    Running,
    Completed,
    Failed,
    Cancelled,
    NeedsRecovery,
}

/// Supporting verification proof attached to an `ActivityRecord`.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(export))]
pub struct DurabilityEvidence {
    pub plan_token: Option<String>,
    pub backup_path: Option<String>,
    pub journal_path: Option<String>,
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub bytes_written: u64,
    pub verified_files: u32,
    #[cfg_attr(feature = "ts", ts(type = "number | null"))]
    pub flushed_at_unix: Option<i64>,
    #[cfg_attr(feature = "ts", ts(type = "number | null"))]
    pub verified_at_unix: Option<i64>,
    #[cfg_attr(feature = "ts", ts(type = "number | null"))]
    pub ejected_at_unix: Option<i64>,
    /// True when bytes were verified on the host filesystem, before on-device boot confirmation.
    pub host_verified_only: bool,
}

/// Unified persisted job entry surfaced in the desktop Activity lens.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(export))]
pub struct ActivityRecord {
    pub id: String,
    pub kind: ActivityKind,
    pub title: String,
    pub detail: String,
    pub target_device: Option<DeviceKind>,
    pub card_label: Option<String>,
    pub stage: DurabilityStage,
    pub status: ActivityStatus,
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub created_at_unix: i64,
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub updated_at_unix: i64,
    #[cfg_attr(feature = "ts", ts(type = "number | null"))]
    pub completed_at_unix: Option<i64>,
    pub error_code: Option<u16>,
    pub error_message: Option<String>,
    pub evidence: DurabilityEvidence,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ladder_transitions_are_monotonic_until_recovery() {
        assert!(DurabilityStage::Planned.can_advance_to(DurabilityStage::Staged));
        assert!(DurabilityStage::Committed.can_advance_to(DurabilityStage::Verified));
        assert!(!DurabilityStage::Verified.can_advance_to(DurabilityStage::Staged));
        assert!(DurabilityStage::Committed.can_advance_to(DurabilityStage::NeedsRecovery));
        assert!(DurabilityStage::NeedsRecovery.can_advance_to(DurabilityStage::Verified));
        assert_eq!(DurabilityStage::SafeToEject.step_index(), Some(5));
        assert_eq!(DurabilityStage::NeedsRecovery.step_index(), None);
    }
}
