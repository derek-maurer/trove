use crate::error::{Result, TroveError};
use crate::identity::Identity;

pub const NOISE_PATTERN: &str = "Noise_XX_25519_ChaChaPoly_SHA256";

/// A post-handshake Noise transport. Each frame is one encrypted and
/// authenticated message; the transport layer (WebSocket/TCP) provides framing.
pub struct SecureChannel {
    transport: snow::TransportState,
}

impl SecureChannel {
    pub fn seal(&mut self, plaintext: &[u8]) -> Result<Vec<u8>> {
        let mut out = vec![0u8; plaintext.len() + 64];
        let len = self
            .transport
            .write_message(plaintext, &mut out)
            .map_err(noise_err)?;
        out.truncate(len);
        Ok(out)
    }

    pub fn open(&mut self, ciphertext: &[u8]) -> Result<Vec<u8>> {
        let mut out = vec![0u8; ciphertext.len() + 64];
        let len = self
            .transport
            .read_message(ciphertext, &mut out)
            .map_err(|e| TroveError::Auth(format!("noise open failed: {e}")))?;
        out.truncate(len);
        Ok(out)
    }
}

/// Step-by-step Noise XX handshake usable over any framed async byte channel
/// (WebSocket frames on the Hub link, length-prefixed frames on raw TCP).
pub struct NoiseHandshake {
    state: snow::HandshakeState,
}

impl NoiseHandshake {
    fn new(identity: &Identity, initiator: bool) -> Result<Self> {
        let params: snow::params::NoiseParams = NOISE_PATTERN
            .parse()
            .map_err(|e| TroveError::Unsupported(format!("noise params: {e}")))?;
        let private = identity.noise_secret_bytes()?;
        let builder = snow::Builder::new(params).local_private_key(&private);
        let state = if initiator {
            builder.build_initiator()
        } else {
            builder.build_responder()
        }
        .map_err(noise_err)?;
        Ok(Self { state })
    }

    pub fn initiator(identity: &Identity) -> Result<Self> {
        Self::new(identity, true)
    }

    pub fn responder(identity: &Identity) -> Result<Self> {
        Self::new(identity, false)
    }

    /// Write the next handshake message (XX: initiator writes #1 and #3, responder #2).
    pub fn write(&mut self, payload: &[u8]) -> Result<Vec<u8>> {
        let mut out = vec![0u8; payload.len() + 256];
        let len = self
            .state
            .write_message(payload, &mut out)
            .map_err(noise_err)?;
        out.truncate(len);
        Ok(out)
    }

    /// Read the peer's next handshake message and return any decrypted payload.
    pub fn read(&mut self, message: &[u8]) -> Result<Vec<u8>> {
        let mut out = vec![0u8; message.len() + 256];
        let len = self
            .state
            .read_message(message, &mut out)
            .map_err(noise_err)?;
        out.truncate(len);
        Ok(out)
    }

    pub fn is_finished(&self) -> bool {
        self.state.is_handshake_finished()
    }

    /// Transition to transport mode and return the channel plus the peer's
    /// authenticated static X25519 key. The caller MUST compare that key with
    /// the pinned key for the expected device.
    pub fn finish(self) -> Result<(SecureChannel, Vec<u8>)> {
        let remote_static = self
            .state
            .get_remote_static()
            .ok_or_else(|| TroveError::Auth("noise handshake finished without remote key".into()))?
            .to_vec();
        let transport = self.state.into_transport_mode().map_err(noise_err)?;
        Ok((SecureChannel { transport }, remote_static))
    }
}

pub struct HandshakeProduct {
    pub initiator: SecureChannel,
    pub responder: SecureChannel,
    pub initiator_remote_static: Vec<u8>,
    pub responder_remote_static: Vec<u8>,
    pub handshake_message_sizes: Vec<usize>,
}

/// Run a complete Noise XX handshake between two local identities. Used by
/// tests and the CLI demo; the Hub/CLI sync paths use `NoiseHandshake` directly.
pub fn handshake_in_memory(initiator: &Identity, responder: &Identity) -> Result<HandshakeProduct> {
    let mut initiator_hs = NoiseHandshake::initiator(initiator)?;
    let mut responder_hs = NoiseHandshake::responder(responder)?;

    let m1 = initiator_hs.write(&[])?;
    responder_hs.read(&m1)?;
    let m2 = responder_hs.write(&[])?;
    initiator_hs.read(&m2)?;
    let m3 = initiator_hs.write(&[])?;
    responder_hs.read(&m3)?;
    let sizes = vec![m1.len(), m2.len(), m3.len()];

    let (initiator_channel, initiator_remote_static) = initiator_hs.finish()?;
    let (responder_channel, responder_remote_static) = responder_hs.finish()?;

    if initiator_remote_static != responder.noise_public_bytes()? {
        return Err(TroveError::Auth(
            "initiator saw an unexpected responder static key".into(),
        ));
    }
    if responder_remote_static != initiator.noise_public_bytes()? {
        return Err(TroveError::Auth(
            "responder saw an unexpected initiator static key".into(),
        ));
    }

    Ok(HandshakeProduct {
        initiator: initiator_channel,
        responder: responder_channel,
        initiator_remote_static,
        responder_remote_static,
        handshake_message_sizes: sizes,
    })
}

fn noise_err(e: snow::Error) -> TroveError {
    TroveError::Auth(format!("noise handshake failed: {e}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn noise_xx_encrypts_both_directions_and_rejects_tamper() {
        let a = Identity::generate();
        let b = Identity::generate();
        let mut product = handshake_in_memory(&a, &b).unwrap();
        assert_eq!(product.handshake_message_sizes.len(), 3);
        assert_eq!(
            product.initiator_remote_static,
            b.noise_public_bytes().unwrap()
        );
        assert_eq!(
            product.responder_remote_static,
            a.noise_public_bytes().unwrap()
        );

        let ciphertext = product.initiator.seal(b"trove ping").unwrap();
        assert_ne!(ciphertext, b"trove ping");
        assert_eq!(product.responder.open(&ciphertext).unwrap(), b"trove ping");

        let reply = product.responder.seal(b"pong").unwrap();
        assert_eq!(product.initiator.open(&reply).unwrap(), b"pong");

        let mut tampered = ciphertext.clone();
        tampered[3] ^= 0x80;
        assert!(product.responder.open(&tampered).is_err());

        let c = Identity::generate();
        let d = Identity::generate();
        let mut other = handshake_in_memory(&c, &d).unwrap();
        assert!(other.responder.open(&ciphertext).is_err());
    }

    #[test]
    fn same_plaintext_encrypts_differently_each_session() {
        let a = Identity::generate();
        let b = Identity::generate();
        let mut one = handshake_in_memory(&a, &b).unwrap();
        let mut two = handshake_in_memory(&a, &b).unwrap();
        let c1 = one.initiator.seal(b"same").unwrap();
        let c2 = two.initiator.seal(b"same").unwrap();
        assert_ne!(c1, c2);
    }
}
