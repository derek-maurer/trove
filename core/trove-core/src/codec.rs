use crate::error::{Result, TroveError};
use serde::de::DeserializeOwned;
use serde::Serialize;

/// Canonical-enough CBOR for signing and storage: fixed struct field order,
/// BTreeMap for maps, no floating-point values in signed types. Both Swift and
/// Kotlin never reconstruct these bytes; only Rust signs and verifies them.
pub fn to_cbor<T: Serialize>(value: &T) -> Result<Vec<u8>> {
    let mut out = Vec::new();
    ciborium::into_writer(value, &mut out)
        .map_err(|e| TroveError::Serialization(format!("cbor encode: {e}")))?;
    Ok(out)
}

pub fn from_cbor<T: DeserializeOwned>(bytes: &[u8]) -> Result<T> {
    ciborium::from_reader(bytes).map_err(|e| TroveError::Serialization(format!("cbor decode: {e}")))
}
