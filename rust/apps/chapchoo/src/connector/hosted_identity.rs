//! Descriptor-only ext4 comparison for a Provider-authorized saved volume.
use chapchoo_rpc::{StagedOriginalIdentifier, StagedOriginalIdentity};
use std::{
    io,
    os::fd::{AsFd, BorrowedFd, OwnedFd},
    process::{Command, Stdio},
    sync::Arc,
};

const HELPER: &str = "/opt/chapchoo/chapchoo-attachment-identity";

pub(super) fn parse_witness(value: &str) -> io::Result<[u8; 32]> {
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

/// The volume witness must come from the verified Docker allocation; a
/// caller-supplied path, filesystem device number, or user token cannot
/// substitute for it. The helper independently verifies mount membership.
pub(super) fn provider_identifier(
    saved: OwnedFd,
    volume: [u8; 32],
) -> Arc<StagedOriginalIdentifier> {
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
            kind: "linux-ext4-docker-v1".into(),
            volume: volume.to_vec(),
            file: reply.stdout,
        })
    })
}
