//! Installation policy for new attachment-bearing Chat publications.

use std::num::NonZeroU64;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AttachmentLimits {
    pub file_bytes: NonZeroU64,
    pub message_bytes: NonZeroU64,
    pub count: NonZeroU64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum AttachmentLimitExceeded {
    #[error("Attachment count exceeds the message limit")]
    Count,
    #[error("Attachment exceeds the per-file byte limit")]
    FileBytes,
    #[error("Total attachment bytes exceed the message limit")]
    MessageBytes,
}

impl Default for AttachmentLimits {
    fn default() -> Self {
        Self {
            file_bytes: NonZeroU64::new(25 * 1024 * 1024).unwrap_or(NonZeroU64::MIN),
            message_bytes: NonZeroU64::new(100 * 1024 * 1024).unwrap_or(NonZeroU64::MIN),
            count: NonZeroU64::new(10).unwrap_or(NonZeroU64::MIN),
        }
    }
}

impl AttachmentLimits {
    /// Check the complete set using actual file sizes. Upload, receipt recovery
    /// and exact-set Retry have separate contracts.
    pub fn check_new_message(self, sizes: &[u64]) -> Result<(), AttachmentLimitExceeded> {
        if u64::try_from(sizes.len()).map_or(true, |count| count > self.count.get()) {
            return Err(AttachmentLimitExceeded::Count);
        }
        let mut total = 0_u64;
        for &size in sizes {
            if size > self.file_bytes.get() {
                return Err(AttachmentLimitExceeded::FileBytes);
            }
            total = total
                .checked_add(size)
                .filter(|&value| value <= self.message_bytes.get())
                .ok_or(AttachmentLimitExceeded::MessageBytes)?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::{AttachmentLimitExceeded, AttachmentLimits};
    use std::num::NonZeroU64;

    #[test]
    fn checks_defaults_whole_sets_and_exact_boundaries() {
        let limits = AttachmentLimits::default();
        let file = 25 * 1024 * 1024;
        assert_eq!(limits.file_bytes.get(), file);
        assert_eq!(limits.message_bytes.get(), 4 * file);
        assert_eq!(limits.count.get(), 10);
        assert_eq!(limits.check_new_message(&[]), Ok(()));
        assert_eq!(limits.check_new_message(&[0; 10]), Ok(()));
        assert_eq!(limits.check_new_message(&[file; 4]), Ok(()));
        assert_eq!(
            limits.check_new_message(&[file + 1]),
            Err(AttachmentLimitExceeded::FileBytes)
        );
        assert_eq!(
            limits.check_new_message(&[file; 5]),
            Err(AttachmentLimitExceeded::MessageBytes)
        );
        assert_eq!(
            limits.check_new_message(&[0; 11]),
            Err(AttachmentLimitExceeded::Count)
        );
    }

    #[test]
    fn aggregate_overflow_is_a_limit_violation() {
        let limits = AttachmentLimits {
            file_bytes: NonZeroU64::MAX,
            message_bytes: NonZeroU64::MAX,
            ..AttachmentLimits::default()
        };
        assert_eq!(
            limits.check_new_message(&[u64::MAX, 1]),
            Err(AttachmentLimitExceeded::MessageBytes)
        );
    }
}
