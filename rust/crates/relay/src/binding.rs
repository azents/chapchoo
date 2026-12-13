//! Bind a registered P-256 key to one *inner* TLS 1.3 connection.
use ring::signature::{ECDSA_P256_SHA256_FIXED, UnparsedPublicKey};
use rustls::{ProtocolVersion, ServerConnection};
use std::fmt;
use zeroize::Zeroizing;

const EXPORTER: &[u8] = b"EXPORTER-Channel-Binding";
const DOMAIN: &[u8] = b"chapchoo.relay.device.v1\0";

/// Session data from the accepted Mac side. Never serialize or log this.
pub struct Binding(Zeroizing<[u8; 32]>);

impl fmt::Debug for Binding {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Binding").finish_non_exhaustive()
    }
}

impl Binding {
    /// RFC 9266 requires an empty context and 32 bytes from the finished handshake.
    pub fn established(tls: &ServerConnection) -> Result<Self, rustls::Error> {
        if tls.is_handshaking()
            || tls.alpn_protocol() != Some(b"h2")
            || tls.protocol_version() != Some(ProtocolVersion::TLSv1_3)
        {
            return Err(rustls::Error::HandshakeNotComplete);
        }
        let mut secret = Zeroizing::new([0; 32]);
        tls.export_keying_material(&mut secret[..], EXPORTER, Some(&[]))?;
        Ok(Self(secret))
    }

    /// All fields have fixed widths. The caller supplies the *current* registration
    /// and a single-use challenge and separately checks revocation at dispatch.
    pub fn verifies(
        &self,
        public_key: &[u8; 65],
        registration: &[u8; 32],
        challenge: &[u8; 32],
        signature: &[u8; 64],
    ) -> bool {
        let mut input = Zeroizing::new(Vec::with_capacity(DOMAIN.len() + 96));
        input.extend_from_slice(DOMAIN);
        input.extend_from_slice(&self.0[..]);
        input.extend_from_slice(registration);
        input.extend_from_slice(challenge);
        UnparsedPublicKey::new(&ECDSA_P256_SHA256_FIXED, public_key)
            .verify(&input, signature)
            .is_ok()
    }
}

#[cfg(test)]
impl Binding {
    pub(super) fn fixture() -> Self {
        Self(Zeroizing::new([9; 32]))
    }
}
