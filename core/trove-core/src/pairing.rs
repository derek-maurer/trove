use crate::error::{Result, TroveError};
use crate::identity::{
    device_id_from_signing_public, random_hex, verify_signature, DevicePublic, Identity,
};
use crate::op::DevicePaired;
use serde::{Deserialize, Serialize};

pub const PROTOCOL_VERSION: u32 = 1;
pub const INVITE_DEFAULT_TTL_MS: u64 = 2 * 60 * 1000;

/// Signed pairing invite displayed as a QR (or shared as a link/code) by an
/// already-trusted device. It is not a bearer secret: the inviter must still
/// confirm the new device and both sides compare the handshake safety code.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct PairingInvite {
    pub v: u32,
    pub vault: String,
    pub vault_name: String,
    pub inviter_device: String,
    pub inviter_name: String,
    pub inviter_signing_public: String,
    pub inviter_noise_public: String,
    pub nonce: String,
    pub issued_at: u64,
    pub expires_at: u64,
    pub sig: String,
}

#[derive(Serialize)]
struct InviteUnsigned<'a> {
    v: u32,
    vault: &'a str,
    vault_name: &'a str,
    inviter_device: &'a str,
    inviter_name: &'a str,
    inviter_signing_public: &'a str,
    inviter_noise_public: &'a str,
    nonce: &'a str,
    issued_at: u64,
    expires_at: u64,
}

impl PairingInvite {
    pub fn create(
        identity: &Identity,
        inviter_name: &str,
        vault: &str,
        vault_name: &str,
        now_ms: u64,
        ttl_ms: u64,
    ) -> Result<Self> {
        let mut invite = Self {
            v: PROTOCOL_VERSION,
            vault: vault.to_string(),
            vault_name: vault_name.to_string(),
            inviter_device: identity.device_id.clone(),
            inviter_name: inviter_name.to_string(),
            inviter_signing_public: identity.signing_public.clone(),
            inviter_noise_public: identity.noise_public.clone(),
            nonce: random_hex(16),
            issued_at: now_ms,
            expires_at: now_ms.saturating_add(ttl_ms),
            sig: String::new(),
        };
        let bytes = invite.signing_bytes()?;
        invite.sig = identity.sign(&bytes)?;
        Ok(invite)
    }

    fn signing_bytes(&self) -> Result<Vec<u8>> {
        let unsigned = InviteUnsigned {
            v: self.v,
            vault: &self.vault,
            vault_name: &self.vault_name,
            inviter_device: &self.inviter_device,
            inviter_name: &self.inviter_name,
            inviter_signing_public: &self.inviter_signing_public,
            inviter_noise_public: &self.inviter_noise_public,
            nonce: &self.nonce,
            issued_at: self.issued_at,
            expires_at: self.expires_at,
        };
        crate::codec::to_cbor(&unsigned)
    }

    pub fn verify(&self, now_ms: u64) -> Result<()> {
        if self.v != PROTOCOL_VERSION {
            return Err(TroveError::Unsupported(format!(
                "invite protocol version {}",
                self.v
            )));
        }
        if self.expires_at <= now_ms {
            return Err(TroveError::Auth("pairing invite has expired".into()));
        }
        if self.expires_at <= self.issued_at {
            return Err(TroveError::Auth(
                "pairing invite has an invalid window".into(),
            ));
        }
        let expected = device_id_from_signing_public(&self.inviter_signing_public)?;
        if expected != self.inviter_device {
            return Err(TroveError::Auth(
                "invite device id does not match its signing key".into(),
            ));
        }
        let bytes = self.signing_bytes()?;
        verify_signature(&self.inviter_signing_public, &bytes, &self.sig)?;
        Ok(())
    }

    pub fn inviter_public(&self) -> DevicePublic {
        DevicePublic {
            device_id: self.inviter_device.clone(),
            signing_public: self.inviter_signing_public.clone(),
            noise_public: self.inviter_noise_public.clone(),
        }
    }

    /// Compact text form for QR codes / links. The CBOR is hex-encoded so it is
    /// easy to embed in a URL fragment later without adding a base64 dependency.
    pub fn to_code(&self) -> Result<String> {
        let bytes = crate::codec::to_cbor(self)?;
        Ok(format!("trove-pair:v1:{}", hex::encode(bytes)))
    }

    pub fn from_code(code: &str) -> Result<Self> {
        let hex_part = code
            .strip_prefix("trove-pair:v1:")
            .ok_or_else(|| TroveError::InvalidData("unsupported pairing code".into()))?;
        let bytes = hex::decode(hex_part)
            .map_err(|_| TroveError::InvalidData("pairing code is not hex".into()))?;
        crate::codec::from_cbor(&bytes)
    }
}

/// Remote pairing code for a Hub: signed invite + the Hub's public base URL.
/// Encoded as `trove-pair:v3:<base64url cbor>` (compact enough for a scannable
/// QR); the older `v2:<hex cbor>` form is still accepted when parsing.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct HubPairingCode {
    pub hub_url: String,
    pub invite: PairingInvite,
}

impl HubPairingCode {
    pub fn new(hub_url: impl Into<String>, invite: PairingInvite) -> Self {
        Self {
            hub_url: hub_url.into().trim_end_matches('/').to_string(),
            invite,
        }
    }

    pub fn to_code(&self) -> Result<String> {
        use base64::engine::general_purpose::URL_SAFE_NO_PAD;
        use base64::Engine as _;
        let bytes = crate::codec::to_cbor(self)?;
        Ok(format!("trove-pair:v3:{}", URL_SAFE_NO_PAD.encode(bytes)))
    }

    pub fn from_code(code: &str) -> Result<Self> {
        use base64::engine::general_purpose::URL_SAFE_NO_PAD;
        use base64::Engine as _;
        let code = code.trim();
        if let Some(encoded) = code.strip_prefix("trove-pair:v3:") {
            let bytes = URL_SAFE_NO_PAD
                .decode(encoded)
                .map_err(|_| TroveError::InvalidData("Hub pairing code is not base64url".into()))?;
            return crate::codec::from_cbor(&bytes);
        }
        if let Some(hex_part) = code.strip_prefix("trove-pair:v2:") {
            let bytes = hex::decode(hex_part)
                .map_err(|_| TroveError::InvalidData("Hub pairing code is not hex".into()))?;
            return crate::codec::from_cbor(&bytes);
        }
        Err(TroveError::InvalidData(
            "unsupported Hub pairing code".into(),
        ))
    }
}

/// Local-network pairing code: signed invite + the inviter's LAN TCP address.
/// Encoded as `trove-pair:v4:<base64url cbor>` so one scan/paste is enough for
/// a new device to reach the inviter without a Hub.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct LanPairingCode {
    pub address: String,
    #[serde(default)]
    pub alternate_addresses: Vec<String>,
    pub invite: PairingInvite,
}

impl LanPairingCode {
    pub fn new(address: impl Into<String>, invite: PairingInvite) -> Self {
        Self {
            address: address.into(),
            alternate_addresses: Vec::new(),
            invite,
        }
    }

    pub fn with_alternates(
        address: impl Into<String>,
        alternate_addresses: Vec<String>,
        invite: PairingInvite,
    ) -> Self {
        Self {
            address: address.into(),
            alternate_addresses,
            invite,
        }
    }

    /// All candidate `ip:port` addresses (primary first), for multi-interface
    /// or VPN hosts where the default route may not be the reachable LAN.
    pub fn addresses(&self) -> Vec<String> {
        let mut out = vec![self.address.clone()];
        for alt in &self.alternate_addresses {
            if !alt.is_empty() && !out.contains(alt) {
                out.push(alt.clone());
            }
        }
        out
    }

    pub fn to_code(&self) -> Result<String> {
        use base64::engine::general_purpose::URL_SAFE_NO_PAD;
        use base64::Engine as _;
        let bytes = crate::codec::to_cbor(self)?;
        Ok(format!("trove-pair:v4:{}", URL_SAFE_NO_PAD.encode(bytes)))
    }

    pub fn from_code(code: &str) -> Result<Self> {
        use base64::engine::general_purpose::URL_SAFE_NO_PAD;
        use base64::Engine as _;
        let code = code.trim();
        let encoded = code
            .strip_prefix("trove-pair:v4:")
            .ok_or_else(|| TroveError::InvalidData("unsupported LAN pairing code".into()))?;
        let bytes = URL_SAFE_NO_PAD
            .decode(encoded)
            .map_err(|_| TroveError::InvalidData("LAN pairing code is not base64url".into()))?;
        crate::codec::from_cbor(&bytes)
    }
}

/// A signed snapshot of the vault's trusted-device roster, handed to a newly
/// paired device over the authenticated pairing channel so it can verify ops
/// from devices it has never directly met. In the native apps this is sent by
/// the inviter right after the safety-code confirmation; for now it is an
/// explicit core call.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct TrustBundle {
    pub v: u32,
    pub vault: String,
    pub issued_by: String,
    pub issued_at: u64,
    pub devices: Vec<DevicePaired>,
    pub sig: String,
}

#[derive(Serialize)]
struct TrustBundleUnsigned<'a> {
    v: u32,
    vault: &'a str,
    issued_by: &'a str,
    issued_at: u64,
    devices: &'a [DevicePaired],
}

impl TrustBundle {
    pub fn create(
        identity: &Identity,
        vault: &str,
        devices: Vec<DevicePaired>,
        issued_at: u64,
    ) -> Result<Self> {
        let mut bundle = Self {
            v: PROTOCOL_VERSION,
            vault: vault.to_string(),
            issued_by: identity.device_id.clone(),
            issued_at,
            devices,
            sig: String::new(),
        };
        bundle.sig = identity.sign(&bundle.signing_bytes()?)?;
        Ok(bundle)
    }

    fn signing_bytes(&self) -> Result<Vec<u8>> {
        crate::codec::to_cbor(&TrustBundleUnsigned {
            v: self.v,
            vault: &self.vault,
            issued_by: &self.issued_by,
            issued_at: self.issued_at,
            devices: &self.devices,
        })
    }

    pub fn verify(&self, vault: &str, issuer_signing_public: &str) -> Result<()> {
        if self.v != PROTOCOL_VERSION || self.vault != vault {
            return Err(TroveError::Auth("trust bundle is for another vault".into()));
        }
        let expected = device_id_from_signing_public(issuer_signing_public)?;
        if expected != self.issued_by {
            return Err(TroveError::Auth(
                "trust bundle issuer does not match signing key".into(),
            ));
        }
        verify_signature(issuer_signing_public, &self.signing_bytes()?, &self.sig)
    }
}

/// Derive a short human-comparable safety code from a Noise handshake's
/// authenticated static keys. Both devices display it after pairing scans.
pub fn safety_code(initiator_noise_public: &[u8], responder_noise_public: &[u8]) -> String {
    let mut sorted = [initiator_noise_public, responder_noise_public];
    sorted.sort();
    let mut data = Vec::with_capacity(sorted[0].len() + sorted[1].len());
    data.extend_from_slice(sorted[0]);
    data.extend_from_slice(sorted[1]);
    let digest = crate::identity::sha256_hex(&data);
    let n = u32::from_str_radix(&digest[..8], 16).unwrap_or(0) % 1_000_000;
    format!("{n:06}")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hlc::now_millis;

    #[test]
    fn invite_round_trips_and_rejects_tamper_and_expiry() {
        let identity = Identity::generate();
        let invite = PairingInvite::create(
            &identity,
            "My MacBook",
            "vault123",
            "My Trove",
            now_millis(),
            INVITE_DEFAULT_TTL_MS,
        )
        .unwrap();
        invite.verify(now_millis()).unwrap();

        let code = invite.to_code().unwrap();
        let decoded = PairingInvite::from_code(&code).unwrap();
        assert_eq!(invite, decoded);

        let mut tampered = invite.clone();
        tampered.vault_name = "Attacker's Trove".into();
        assert!(tampered.verify(now_millis()).is_err());

        assert!(invite.verify(invite.expires_at + 1).is_err());
    }

    #[test]
    fn hub_pairing_code_round_trips_v3_and_reads_legacy_v2() {
        let identity = Identity::generate();
        let invite = PairingInvite::create(
            &identity,
            "My MacBook",
            "vault123",
            "My Trove",
            now_millis(),
            INVITE_DEFAULT_TTL_MS,
        )
        .unwrap();
        let pair = HubPairingCode::new("https://trove.example.com/", invite.clone());
        let code = pair.to_code().unwrap();
        assert!(code.starts_with("trove-pair:v3:"));
        let decoded = HubPairingCode::from_code(&code).unwrap();
        assert_eq!(decoded.hub_url, "https://trove.example.com");
        assert_eq!(decoded.invite, invite);

        // Legacy v2 hex codes from earlier builds/Hub versions keep working.
        let legacy = format!(
            "trove-pair:v2:{}",
            hex::encode(crate::codec::to_cbor(&pair).unwrap())
        );
        assert_eq!(HubPairingCode::from_code(&legacy).unwrap(), pair);
        assert!(HubPairingCode::from_code("trove-pair:v1:nope").is_err());
    }

    #[test]
    fn lan_pairing_code_round_trips() {
        let identity = Identity::generate();
        let invite = PairingInvite::create(
            &identity,
            "My MacBook",
            "vault123",
            "My Trove",
            now_millis(),
            INVITE_DEFAULT_TTL_MS,
        )
        .unwrap();
        let pair = LanPairingCode::with_alternates(
            "192.168.1.20:47822",
            vec!["10.0.0.5:47822".into()],
            invite.clone(),
        );
        let code = pair.to_code().unwrap();
        assert!(code.starts_with("trove-pair:v4:"));
        let decoded = LanPairingCode::from_code(&code).unwrap();
        assert_eq!(decoded.address, "192.168.1.20:47822");
        assert_eq!(decoded.addresses().len(), 2);
        assert_eq!(decoded.invite, invite);
        assert!(LanPairingCode::from_code("trove-pair:v3:nope").is_err());
    }
}
