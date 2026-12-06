//! Descriptor-only ext4 comparison for a Provider-authorized saved volume.
#[cfg(target_os = "linux")]
use chapchoo_rpc::{StagedOriginalIdentifier, StagedOriginalIdentity};
#[cfg(any(target_os = "linux", test))]
use std::io;
#[cfg(target_os = "linux")]
use std::{
    os::fd::{AsFd, BorrowedFd, OwnedFd},
    process::{Command, Stdio},
    sync::Arc,
};

#[cfg(target_os = "linux")]
const HELPER: &str = "/opt/chapchoo/chapchoo-attachment-identity";

/// The scheme and witness describe one Provider-authorized saved allocation.
#[derive(Clone, Copy)]
pub(super) struct SavedVolume {
    kind: &'static str,
    witness: [u8; 32],
}

impl SavedVolume {
    #[cfg(any(target_os = "linux", test))]
    pub(super) fn docker(value: &str) -> io::Result<Self> {
        Ok(Self {
            kind: "linux-ext4-docker-v1",
            witness: parse_witness(value)?,
        })
    }

    pub(super) fn matches(self, kind: &str, witness: &[u8]) -> bool {
        self.kind == kind && self.witness == witness
    }

    /// The helper checks that the original's descriptor belongs to this mount.
    #[cfg(target_os = "linux")]
    pub(super) fn identifier(self, saved: OwnedFd) -> Arc<StagedOriginalIdentifier> {
        Arc::new(move |file: BorrowedFd<'_>| {
            let reply = Command::new(HELPER)
                .env_clear()
                .stdin(Stdio::from(file.try_clone_to_owned()?))
                .stderr(Stdio::from(saved.as_fd().try_clone_to_owned()?))
                .output()?;
            if !reply.status.success() || reply.stdout.len() != 12 {
                return Err(io::Error::other("Saved volume file evidence unavailable"));
            }
            Ok(StagedOriginalIdentity {
                kind: self.kind.into(),
                volume: self.witness.to_vec(),
                file: reply.stdout,
            })
        })
    }
}

#[cfg(any(target_os = "linux", test))]
fn parse_witness(value: &str) -> io::Result<[u8; 32]> {
    let bad = || io::Error::new(io::ErrorKind::InvalidInput, "Invalid saved-volume witness");
    if value.len() != 64
        || !value
            .bytes()
            .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
    {
        return Err(bad());
    }
    let mut witness = [0; 32];
    for (index, byte) in witness.iter_mut().enumerate() {
        *byte = u8::from_str_radix(&value[index * 2..index * 2 + 2], 16).map_err(|_| bad())?;
    }
    Ok(witness)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn saved_volume_matches_only_the_exact_provider_witness_and_scheme() -> io::Result<()> {
        let volume = SavedVolume::docker(&"ab".repeat(32))?;
        assert!(volume.matches("linux-ext4-docker-v1", &[0xab; 32]));
        assert!(!volume.matches("other-scheme", &[0xab; 32]));
        assert!(!volume.matches("linux-ext4-docker-v1", &[0xab; 31]));
        assert!(!volume.matches("linux-ext4-docker-v1", &[0xac; 32]));
        assert!(SavedVolume::docker(&"AB".repeat(32)).is_err());
        assert!(SavedVolume::docker(&"ab".repeat(31)).is_err());
        Ok(())
    }
}
