use crate::error::{Result, TroveError};
use crate::hlc::Hlc;
use ed25519_dalek::{Signature, Signer, SigningKey, Verifier, VerifyingKey};
use rand::rngs::OsRng;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::fmt;
use std::path::Path;
use x25519_dalek::{PublicKey as X25519PublicKey, StaticSecret};

/// Full local identity: Ed25519 signing key + X25519 static key for Noise.
/// Serialized only into the app-private identity file (Keychain/Keystore wrapping
/// arrives with the native platform shells).
#[derive(Clone, Serialize, Deserialize)]
pub struct Identity {
    pub device_id: String,
    pub signing_public: String,
    signing_secret: String,
    pub noise_public: String,
    noise_secret: String,
}

/// Public half of a device identity, as recorded by `device.paired` ops.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct DevicePublic {
    pub device_id: String,
    pub signing_public: String,
    pub noise_public: String,
}

impl fmt::Debug for Identity {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        // Never print secret key material in logs or panics.
        f.debug_struct("Identity")
            .field("device_id", &self.device_id)
            .field("signing_public", &self.signing_public)
            .field("noise_public", &self.noise_public)
            .field("signing_secret", &"<redacted>")
            .field("noise_secret", &"<redacted>")
            .finish()
    }
}

impl Identity {
    pub fn generate() -> Self {
        let signing = SigningKey::generate(&mut OsRng);
        let signing_public = hex::encode(signing.verifying_key().to_bytes());
        let signing_secret = hex::encode(signing.to_bytes());
        let device_id =
            device_id_from_signing_public(&signing_public).expect("valid generated key");

        let noise_secret = StaticSecret::random_from_rng(OsRng);
        let noise_public = X25519PublicKey::from(&noise_secret);

        Self {
            device_id,
            signing_public,
            signing_secret,
            noise_public: hex::encode(noise_public.as_bytes()),
            noise_secret: hex::encode(noise_secret.to_bytes()),
        }
    }

    pub fn public(&self) -> DevicePublic {
        DevicePublic {
            device_id: self.device_id.clone(),
            signing_public: self.signing_public.clone(),
            noise_public: self.noise_public.clone(),
        }
    }

    pub fn sign(&self, message: &[u8]) -> Result<String> {
        let secret = decode_fixed::<32>(&self.signing_secret, "signing secret")?;
        let key = SigningKey::from_bytes(&secret);
        let sig: Signature = key.sign(message);
        Ok(hex::encode(sig.to_bytes()))
    }

    pub fn noise_secret_bytes(&self) -> Result<[u8; 32]> {
        decode_fixed::<32>(&self.noise_secret, "noise secret")
    }

    pub fn noise_public_bytes(&self) -> Result<[u8; 32]> {
        decode_fixed::<32>(&self.noise_public, "noise public")
    }
}

impl DevicePublic {
    pub fn from_identity(identity: &Identity) -> Self {
        identity.public()
    }

    pub fn validate(&self) -> Result<()> {
        let expected = device_id_from_signing_public(&self.signing_public)?;
        if expected != self.device_id {
            return Err(TroveError::InvalidData(
                "device id does not match signing public key".into(),
            ));
        }
        decode_fixed::<32>(&self.noise_public, "noise public")?;
        Ok(())
    }
}

pub fn device_id_from_signing_public(signing_public_hex: &str) -> Result<String> {
    let bytes = hex::decode(signing_public_hex)
        .map_err(|_| TroveError::InvalidData("signing public key is not hex".into()))?;
    if bytes.len() != 32 {
        return Err(TroveError::InvalidData(
            "signing public key must be 32 bytes".into(),
        ));
    }
    let digest = Sha256::digest(&bytes);
    Ok(hex::encode(&digest[..16]))
}

pub fn verify_signature(
    signing_public_hex: &str,
    message: &[u8],
    signature_hex: &str,
) -> Result<()> {
    let public = decode_fixed::<32>(signing_public_hex, "signing public key")?;
    let verifying = VerifyingKey::from_bytes(&public)
        .map_err(|e| TroveError::Auth(format!("invalid signing public key: {e}")))?;
    let sig_bytes =
        hex::decode(signature_hex).map_err(|_| TroveError::Auth("signature is not hex".into()))?;
    let sig = Signature::from_slice(&sig_bytes)
        .map_err(|_| TroveError::Auth("signature must be 64 bytes".into()))?;
    verifying
        .verify(message, &sig)
        .map_err(|_| TroveError::Auth("signature verification failed".into()))
}

pub fn decode_fixed<const N: usize>(value: &str, label: &str) -> Result<[u8; N]> {
    let bytes =
        hex::decode(value).map_err(|_| TroveError::InvalidData(format!("{label} is not hex")))?;
    bytes
        .try_into()
        .map_err(|_| TroveError::InvalidData(format!("{label} must be {N} bytes")))
}

pub fn random_hex(bytes: usize) -> String {
    use rand::RngCore;
    let mut buf = vec![0u8; bytes];
    OsRng.fill_bytes(&mut buf);
    hex::encode(buf)
}

pub fn sha256_hex(data: &[u8]) -> String {
    hex::encode(Sha256::digest(data))
}

/// Read an identity file. The caller owns file permissions; `write_identity`
/// creates the file with 0600 on Unix.
pub fn read_identity(path: &Path) -> Result<Identity> {
    let data = std::fs::read(path)?;
    let identity: Identity = serde_json::from_slice(&data)
        .map_err(|e| TroveError::Serialization(format!("identity: {e}")))?;
    Ok(identity)
}

pub fn write_identity(path: &Path, identity: &Identity) -> Result<()> {
    let data = serde_json::to_vec_pretty(identity)
        .map_err(|e| TroveError::Serialization(format!("identity: {e}")))?;
    #[cfg(unix)]
    {
        use std::io::Write;
        use std::os::unix::fs::OpenOptionsExt;
        let mut f = std::fs::OpenOptions::new()
            .create(true)
            .truncate(true)
            .write(true)
            .mode(0o600)
            .open(path)?;
        f.write_all(&data)?;
        f.sync_all()?;
    }
    #[cfg(not(unix))]
    {
        std::fs::write(path, &data)?;
    }
    Ok(())
}

/// Convenience for UI and tests: create an unexpired HLC for display/debug.
pub fn hlc_now(device: &str) -> Hlc {
    Hlc {
        millis: crate::hlc::now_millis(),
        counter: 0,
        device: device.into(),
    }
}
