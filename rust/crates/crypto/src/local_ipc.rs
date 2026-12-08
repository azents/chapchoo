use chacha20poly1305::{
    XChaCha20Poly1305, XNonce,
    aead::{Aead, Generate, KeyInit, Payload},
};
use hkdf::Hkdf;
use sha2::Sha256;
use std::fmt;
use zeroize::Zeroizing;

use crate::CryptoError;

const KEY_CONTEXT: &[u8] = b"chapchoo/standalone-ipc/v1";
const NONCE_BYTES: usize = 24;

#[derive(Clone, Copy, Debug)]
pub enum LocalIpcDirection {
    Request,
    Response,
}

/// Seals one request and its reply to a fresh server-generated challenge.
pub struct LocalIpcKey(Zeroizing<[u8; 32]>);

impl fmt::Debug for LocalIpcKey {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("LocalIpcKey([REDACTED])")
    }
}

impl LocalIpcKey {
    pub fn challenge() -> Result<[u8; 32], CryptoError> {
        let mut challenge = [0; 32];
        getrandom::fill(&mut challenge).map_err(CryptoError::Random)?;
        Ok(challenge)
    }

    pub(crate) fn derive(installation: &[u8; 32]) -> Result<Self, CryptoError> {
        let mut key = Zeroizing::new([0; 32]);
        Hkdf::<Sha256>::new(None, installation)
            .expand(KEY_CONTEXT, key.as_mut())
            .map_err(|_| CryptoError::Protection)?;
        Ok(Self(key))
    }

    pub fn seal(
        &self,
        challenge: &[u8; 32],
        direction: LocalIpcDirection,
        plaintext: &[u8],
    ) -> Result<Vec<u8>, CryptoError> {
        let nonce = XNonce::try_generate().map_err(CryptoError::Random)?;
        let mut frame = nonce.to_vec();
        frame.extend(
            XChaCha20Poly1305::new_from_slice(self.0.as_slice())
                .map_err(|_| CryptoError::Protection)?
                .encrypt(
                    &nonce,
                    Payload {
                        msg: plaintext,
                        aad: &binding(challenge, direction),
                    },
                )
                .map_err(|_| CryptoError::Protection)?,
        );
        Ok(frame)
    }

    pub fn open(
        &self,
        challenge: &[u8; 32],
        direction: LocalIpcDirection,
        frame: &[u8],
    ) -> Result<Zeroizing<Vec<u8>>, CryptoError> {
        let (nonce, ciphertext) = frame
            .split_first_chunk::<NONCE_BYTES>()
            .ok_or(CryptoError::InvalidCiphertext)?;
        XChaCha20Poly1305::new_from_slice(self.0.as_slice())
            .map_err(|_| CryptoError::Protection)?
            .decrypt(
                &XNonce::from(*nonce),
                Payload {
                    msg: ciphertext,
                    aad: &binding(challenge, direction),
                },
            )
            .map(Zeroizing::new)
            .map_err(|_| CryptoError::InvalidCiphertext)
    }
}

fn binding(challenge: &[u8; 32], direction: LocalIpcDirection) -> [u8; 33] {
    let mut binding = [0; 33];
    binding[..32].copy_from_slice(challenge);
    binding[32] = match direction {
        LocalIpcDirection::Request => 1,
        LocalIpcDirection::Response => 2,
    };
    binding
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frames_require_the_installation_challenge_and_direction() -> Result<(), CryptoError> {
        let key = LocalIpcKey::derive(&[1; 32])?;
        let other_installation = LocalIpcKey::derive(&[2; 32])?;
        let challenge = LocalIpcKey::challenge()?;
        let frame = key.seal(&challenge, LocalIpcDirection::Request, b"local operation")?;
        assert_eq!(
            key.open(&challenge, LocalIpcDirection::Request, &frame)?
                .as_slice(),
            b"local operation"
        );
        assert!(
            other_installation
                .open(&challenge, LocalIpcDirection::Request, &frame)
                .is_err()
        );
        assert!(
            key.open(&challenge, LocalIpcDirection::Response, &frame)
                .is_err()
        );
        assert!(
            key.open(
                &LocalIpcKey::challenge()?,
                LocalIpcDirection::Request,
                &frame
            )
            .is_err()
        );
        Ok(())
    }
}
