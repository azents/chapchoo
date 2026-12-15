//! Descriptor-only ext4 comparison for a Provider-authorized saved volume.
#[cfg(target_os = "linux")]
use chapchoo_rpc::{StagedOriginalIdentifier, StagedOriginalIdentity};
#[cfg(any(target_os = "linux", test))]
use std::io;
use std::os::fd::OwnedFd;
#[cfg(target_os = "linux")]
use std::{
    os::fd::{AsFd, BorrowedFd},
    process::{Command, Stdio},
    sync::Arc,
};

#[cfg(target_os = "linux")]
const HELPER: &str = "/opt/chapchoo/chapchoo-attachment-identity";

/// One observation attempt for the exact connected route. No user file or
/// newly resolved path is passed to the packaged helper.
pub(super) async fn observe_saved_mount(
    pod_uid: Option<&str>,
    descriptor: Option<&OwnedFd>,
) -> Option<chapchoo_protocol::control::ConnectorSavedMount> {
    let pod_uid = pod_uid.filter(|uid| valid_pod_uid(uid))?;
    #[cfg(target_os = "linux")]
    let evidence = {
        use tokio::io::AsyncReadExt;
        use tokio::process::Command as AsyncCommand;
        let descriptor = descriptor?.as_fd().try_clone_to_owned().ok()?;
        let mut child = AsyncCommand::new(HELPER)
            .arg("--saved-root")
            .env_clear()
            .stdin(Stdio::from(descriptor))
            .stderr(Stdio::null())
            .stdout(Stdio::piped())
            .kill_on_drop(true)
            .spawn()
            .ok()?;
        let result = tokio::time::timeout(std::time::Duration::from_millis(500), async {
            let mut evidence = Vec::with_capacity(21);
            child
                .stdout
                .take()?
                .take(21)
                .read_to_end(&mut evidence)
                .await
                .ok()?;
            if evidence.len() == 20 && child.wait().await.ok()?.success() {
                Some(evidence)
            } else {
                None
            }
        })
        .await;
        match result {
            Ok(Some(evidence)) => evidence,
            _ => {
                let _ = child.kill().await;
                return None;
            }
        }
    };
    #[cfg(target_os = "linux")]
    return Some(chapchoo_protocol::control::ConnectorSavedMount {
        pod_uid: pod_uid.into(),
        ext4_root: evidence,
    });
    #[cfg(not(target_os = "linux"))]
    {
        let _ = (pod_uid, descriptor);
        None
    }
}

fn valid_pod_uid(value: &str) -> bool {
    // Treat the Kubernetes object UID as opaque, but never send an unbounded
    // or free-form deployment value over the component stream.
    !value.is_empty()
        && value.len() <= 128
        && value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-')
}

/// The scheme and witness describe one Provider-authorized saved allocation.
#[derive(Clone, Copy)]
pub(super) enum SavedVolume {
    #[cfg(any(target_os = "linux", test))]
    Docker([u8; 32]),
    Kubernetes([u8; 20]),
    #[cfg(target_os = "macos")]
    Mac([u8; 16]),
}

impl SavedVolume {
    #[cfg(any(target_os = "linux", test))]
    pub(super) fn docker(value: &str) -> io::Result<Self> {
        Ok(Self::Docker(parse_witness(value)?))
    }

    pub(super) fn kubernetes(evidence: &[u8]) -> Option<Self> {
        Some(Self::Kubernetes(evidence.try_into().ok()?))
    }

    fn identity(&self) -> (&'static str, &[u8]) {
        match self {
            #[cfg(any(target_os = "linux", test))]
            Self::Docker(witness) => ("linux-ext4-docker-v1", witness),
            Self::Kubernetes(witness) => ("linux-ext4-kubernetes-v1", witness),
            #[cfg(target_os = "macos")]
            Self::Mac(witness) => (super::mac_identity::KIND, witness),
        }
    }

    pub(super) fn matches(self, kind: &str, witness: &[u8]) -> bool {
        self.identity() == (kind, witness)
    }

    /// The helper checks that the original's descriptor belongs to this mount.
    #[cfg(target_os = "linux")]
    pub(super) fn identifier(self, saved: OwnedFd) -> Arc<StagedOriginalIdentifier> {
        Arc::new(move |file: BorrowedFd<'_>, _| {
            let reply = Command::new(HELPER)
                .env_clear()
                .stdin(Stdio::from(file.try_clone_to_owned()?))
                .stderr(Stdio::from(saved.as_fd().try_clone_to_owned()?))
                .output()?;
            if !reply.status.success() || reply.stdout.len() != 12 {
                return Err(io::Error::other("Saved volume file evidence unavailable"));
            }
            let (kind, witness) = self.identity();
            Ok(StagedOriginalIdentity {
                kind: kind.into(),
                volume: witness.to_vec(),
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

    #[tokio::test]
    async fn absent_or_invalid_kubernetes_input_has_no_observation() {
        assert!(observe_saved_mount(None, None).await.is_none());
        assert!(
            observe_saved_mount(Some("valid-pod-uid"), None)
                .await
                .is_none()
        );
        assert!(valid_pod_uid("valid-pod-uid"));
        for value in ["", "wrong/path", "wrong\nuid", &"a".repeat(129)] {
            assert!(!valid_pod_uid(value));
        }
    }

    #[test]
    fn saved_volume_matches_only_the_exact_provider_witness_and_scheme() -> io::Result<()> {
        let volume = SavedVolume::docker(&"ab".repeat(32))?;
        assert!(volume.matches("linux-ext4-docker-v1", &[0xab; 32]));
        assert!(!volume.matches("other-scheme", &[0xab; 32]));
        assert!(!volume.matches("linux-ext4-docker-v1", &[0xab; 31]));
        assert!(!volume.matches("linux-ext4-docker-v1", &[0xac; 32]));
        assert!(SavedVolume::docker(&"AB".repeat(32)).is_err());
        assert!(SavedVolume::docker(&"ab".repeat(31)).is_err());
        assert!(SavedVolume::kubernetes(&[0xab; 19]).is_none());
        let mounted = SavedVolume::kubernetes(&[0xab; 20])
            .ok_or_else(|| io::Error::other("Missing root witness"))?;
        assert!(mounted.matches("linux-ext4-kubernetes-v1", &[0xab; 20]));
        assert!(!mounted.matches("linux-ext4-kubernetes-v1", &[0xac; 20]));
        assert!(!mounted.matches("linux-ext4-docker-v1", &[0xab; 20]));
        Ok(())
    }
}
