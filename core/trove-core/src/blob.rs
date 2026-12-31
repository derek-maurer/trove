use crate::codec::{from_cbor, to_cbor};
use crate::error::{Result, TroveError};
use crate::identity::{random_hex, sha256_hex};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::fs::{self, File};
use std::io::{BufWriter, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};

pub const CHUNK_SIZE: u32 = 4 * 1024 * 1024;

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct ChunkInfo {
    pub index: u32,
    pub hash: String,
    pub len: u32,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct Manifest {
    pub v: u32,
    pub content_hash: String,
    pub size: u64,
    pub chunk_size: u32,
    pub chunks: Vec<ChunkInfo>,
}

#[derive(Clone, Debug)]
pub struct ImportedBlob {
    pub content_hash: String,
    pub manifest_hash: String,
    pub manifest: Manifest,
    pub deduped: bool,
}

impl Manifest {
    pub fn new(content_hash: String, size: u64, chunk_size: u32, chunks: Vec<ChunkInfo>) -> Self {
        Self {
            v: 1,
            content_hash,
            size,
            chunk_size,
            chunks,
        }
    }

    pub fn to_bytes(&self) -> Result<Vec<u8>> {
        to_cbor(self)
    }

    pub fn hash(&self) -> Result<String> {
        Ok(sha256_hex(&self.to_bytes()?))
    }

    pub fn verify_structure(&self) -> Result<()> {
        ensure_hash(&self.content_hash, "content hash")?;
        if self.chunk_size == 0 {
            return Err(TroveError::InvalidData("chunk size must be > 0".into()));
        }
        let mut total: u64 = 0;
        for (i, chunk) in self.chunks.iter().enumerate() {
            if chunk.index != i as u32 {
                return Err(TroveError::InvalidData(format!(
                    "chunk index {} out of sequence at {i}",
                    chunk.index
                )));
            }
            ensure_hash(&chunk.hash, "chunk hash")?;
            if chunk.len == 0 || chunk.len > self.chunk_size {
                return Err(TroveError::InvalidData("invalid chunk length".into()));
            }
            if i + 1 < self.chunks.len() && chunk.len != self.chunk_size {
                return Err(TroveError::InvalidData(
                    "non-final chunk shorter than chunk size".into(),
                ));
            }
            total += chunk.len as u64;
        }
        if total != self.size {
            return Err(TroveError::InvalidData(format!(
                "manifest chunks sum to {total}, expected {}",
                self.size
            )));
        }
        Ok(())
    }
}

pub fn ensure_hash(value: &str, label: &str) -> Result<()> {
    if value.len() != 64 || !value.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(TroveError::InvalidData(format!(
            "{label} must be 64 hex characters"
        )));
    }
    Ok(())
}

#[derive(Clone, Debug)]
pub struct BlobStore {
    root: PathBuf,
}

impl BlobStore {
    pub fn open(root: impl Into<PathBuf>) -> Result<Self> {
        let root = root.into();
        fs::create_dir_all(root.join("blobs"))?;
        fs::create_dir_all(root.join("manifests"))?;
        fs::create_dir_all(root.join("partial"))?;
        fs::create_dir_all(root.join("tmp"))?;
        Ok(Self { root })
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    pub fn blob_path(&self, content_hash: &str) -> Result<PathBuf> {
        ensure_hash(content_hash, "content hash")?;
        Ok(self.root.join("blobs").join(content_hash))
    }

    pub fn manifest_path(&self, manifest_hash: &str) -> Result<PathBuf> {
        ensure_hash(manifest_hash, "manifest hash")?;
        Ok(self
            .root
            .join("manifests")
            .join(format!("{manifest_hash}.cbor")))
    }

    fn partial_dir(&self, content_hash: &str) -> Result<PathBuf> {
        ensure_hash(content_hash, "content hash")?;
        Ok(self.root.join("partial").join(content_hash))
    }

    fn partial_chunk_path(&self, manifest: &Manifest, index: u32) -> Result<PathBuf> {
        if index as usize >= manifest.chunks.len() {
            return Err(TroveError::InvalidData(format!(
                "chunk {index} out of range"
            )));
        }
        Ok(self
            .partial_dir(&manifest.content_hash)?
            .join(format!("{index}.chunk")))
    }

    pub fn has_blob(&self, content_hash: &str) -> bool {
        self.blob_path(content_hash)
            .map(|p| p.is_file())
            .unwrap_or(false)
    }

    pub fn blob_size(&self, content_hash: &str) -> Result<Option<u64>> {
        let path = self.blob_path(content_hash)?;
        match fs::metadata(path) {
            Ok(m) => Ok(Some(m.len())),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(e.into()),
        }
    }

    /// Stream a reader into the content-addressed store. The whole file hash and
    /// each chunk hash are computed without loading the file into memory beyond
    /// one chunk.
    pub fn import_reader<R: Read>(&self, reader: R) -> Result<ImportedBlob> {
        self.import_reader_with_chunk_size(reader, CHUNK_SIZE)
    }

    pub fn import_reader_with_chunk_size<R: Read>(
        &self,
        mut reader: R,
        chunk_size: u32,
    ) -> Result<ImportedBlob> {
        if chunk_size == 0 {
            return Err(TroveError::InvalidData("chunk size must be > 0".into()));
        }
        let tmp_path = self
            .root
            .join("tmp")
            .join(format!("{}.part", random_hex(8)));
        let tmp_file = File::create(&tmp_path)?;
        let mut writer = BufWriter::new(tmp_file);
        let mut full_hasher = Sha256::new();
        let mut chunks: Vec<ChunkInfo> = Vec::new();
        let mut buf = vec![0u8; chunk_size as usize];
        let mut total_size: u64 = 0;

        loop {
            let mut filled = 0usize;
            let mut eof = false;
            while filled < buf.len() {
                let n = reader.read(&mut buf[filled..])?;
                if n == 0 {
                    eof = true;
                    break;
                }
                filled += n;
            }
            if filled > 0 {
                let data = &buf[..filled];
                full_hasher.update(data);
                writer.write_all(data)?;
                let chunk_hash = sha256_hex(data);
                chunks.push(ChunkInfo {
                    index: chunks.len() as u32,
                    hash: chunk_hash,
                    len: filled as u32,
                });
                total_size += filled as u64;
            }
            if eof || filled < buf.len() {
                break;
            }
        }
        writer.flush()?;
        drop(writer);

        let content_hash = hex::encode(full_hasher.finalize());
        let manifest = Manifest::new(content_hash.clone(), total_size, chunk_size, chunks);
        manifest.verify_structure()?;
        let manifest_bytes = manifest.to_bytes()?;
        let manifest_hash = sha256_hex(&manifest_bytes);
        let manifest_path = self.manifest_path(&manifest_hash)?;
        if !manifest_path.is_file() {
            atomic_write(&manifest_path, &manifest_bytes)?;
        }

        let blob_path = self.blob_path(&content_hash)?;
        let deduped = blob_path.is_file();
        if deduped {
            fs::remove_file(&tmp_path)?;
        } else {
            fs::rename(&tmp_path, &blob_path)?;
        }

        Ok(ImportedBlob {
            content_hash,
            manifest_hash,
            manifest,
            deduped,
        })
    }

    pub fn put_manifest(&self, manifest: &Manifest) -> Result<String> {
        manifest.verify_structure()?;
        let bytes = manifest.to_bytes()?;
        let hash = sha256_hex(&bytes);
        let path = self.manifest_path(&hash)?;
        if !path.is_file() {
            atomic_write(&path, &bytes)?;
        }
        Ok(hash)
    }

    pub fn get_manifest(&self, manifest_hash: &str) -> Result<Manifest> {
        let path = self.manifest_path(manifest_hash)?;
        let bytes = fs::read(&path).map_err(|e| match e.kind() {
            std::io::ErrorKind::NotFound => {
                TroveError::NotFound(format!("manifest {manifest_hash}"))
            }
            _ => TroveError::Io(e),
        })?;
        if sha256_hex(&bytes) != manifest_hash {
            return Err(TroveError::Auth(format!(
                "manifest {manifest_hash} does not match its hash"
            )));
        }
        let manifest: Manifest = from_cbor(&bytes)?;
        manifest.verify_structure()?;
        Ok(manifest)
    }

    /// Read and verify a single chunk from a complete blob.
    pub fn read_chunk(&self, manifest: &Manifest, index: u32) -> Result<Vec<u8>> {
        manifest.verify_structure()?;
        let chunk = manifest
            .chunks
            .get(index as usize)
            .ok_or_else(|| TroveError::InvalidData(format!("chunk {index} out of range")))?;
        if chunk.index != index {
            return Err(TroveError::InvalidData(
                "chunk manifest index mismatch".into(),
            ));
        }
        let path = self.blob_path(&manifest.content_hash)?;
        let mut file = File::open(&path).map_err(|e| match e.kind() {
            std::io::ErrorKind::NotFound => {
                TroveError::NotFound(format!("blob {}", manifest.content_hash))
            }
            _ => TroveError::Io(e),
        })?;
        let offset = index as u64 * manifest.chunk_size as u64;
        file.seek(SeekFrom::Start(offset))?;
        let mut data = vec![0u8; chunk.len as usize];
        file.read_exact(&mut data)?;
        if sha256_hex(&data) != chunk.hash {
            return Err(TroveError::Auth(format!(
                "chunk {index} hash mismatch for {}",
                manifest.content_hash
            )));
        }
        Ok(data)
    }

    pub fn read_blob(&self, content_hash: &str) -> Result<Vec<u8>> {
        let path = self.blob_path(content_hash)?;
        fs::read(path).map_err(|e| match e.kind() {
            std::io::ErrorKind::NotFound => TroveError::NotFound(format!("blob {content_hash}")),
            _ => TroveError::Io(e),
        })
    }

    pub fn import_blob_bytes(&self, bytes: &[u8]) -> Result<ImportedBlob> {
        self.import_reader(std::io::Cursor::new(bytes))
    }

    pub fn export_blob(&self, content_hash: &str, destination: &Path) -> Result<()> {
        let source = self.blob_path(content_hash)?;
        if !source.is_file() {
            return Err(TroveError::NotFound(format!("blob {content_hash}")));
        }
        if let Some(parent) = destination.parent() {
            if !parent.as_os_str().is_empty() {
                fs::create_dir_all(parent)?;
            }
        }
        fs::copy(&source, destination)?;
        Ok(())
    }

    /// Remove the local bytes of a file. The manifest stays so metadata and
    /// re-fetch requests remain possible; the ledger is untouched.
    pub fn remove_blob(&self, content_hash: &str) -> Result<bool> {
        let path = self.blob_path(content_hash)?;
        match fs::remove_file(path) {
            Ok(()) => Ok(true),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(false),
            Err(e) => Err(e.into()),
        }
    }

    pub fn missing_chunks(&self, manifest: &Manifest) -> Result<Vec<u32>> {
        manifest.verify_structure()?;
        let dir = self.partial_dir(&manifest.content_hash)?;
        let mut missing = Vec::new();
        for chunk in &manifest.chunks {
            if !dir.join(format!("{}.chunk", chunk.index)).is_file() {
                missing.push(chunk.index);
            }
        }
        Ok(missing)
    }

    /// Store one verified chunk of an in-progress transfer. Resumable across
    /// process restarts because chunks live on disk until finalize.
    pub fn store_partial_chunk(&self, manifest: &Manifest, index: u32, bytes: &[u8]) -> Result<()> {
        manifest.verify_structure()?;
        let chunk = manifest
            .chunks
            .get(index as usize)
            .ok_or_else(|| TroveError::InvalidData(format!("chunk {index} out of range")))?;
        if bytes.len() != chunk.len as usize {
            return Err(TroveError::InvalidData(format!(
                "chunk {index} length {}, expected {}",
                bytes.len(),
                chunk.len
            )));
        }
        if sha256_hex(bytes) != chunk.hash {
            return Err(TroveError::Auth(format!(
                "chunk {index} hash mismatch for {}",
                manifest.content_hash
            )));
        }
        let dir = self.partial_dir(&manifest.content_hash)?;
        fs::create_dir_all(&dir)?;
        let path = self.partial_chunk_path(manifest, index)?;
        atomic_write(&path, bytes)
    }

    /// Assemble a fully received file, verify every chunk and the whole-file
    /// hash, then atomically publish it. Returns the content hash.
    pub fn finalize_partial(&self, manifest: &Manifest) -> Result<String> {
        manifest.verify_structure()?;
        if self.has_blob(&manifest.content_hash) {
            let _ = fs::remove_dir_all(self.partial_dir(&manifest.content_hash)?);
            return Ok(manifest.content_hash.clone());
        }
        let missing = self.missing_chunks(manifest)?;
        if !missing.is_empty() {
            return Err(TroveError::MissingChunks(missing));
        }
        let tmp_path = self
            .root
            .join("tmp")
            .join(format!("{}.assemble", random_hex(8)));
        let tmp_file = File::create(&tmp_path)?;
        let mut writer = BufWriter::new(tmp_file);
        let mut full_hasher = Sha256::new();
        for chunk in &manifest.chunks {
            let path = self.partial_chunk_path(manifest, chunk.index)?;
            let data = fs::read(&path)?;
            if data.len() != chunk.len as usize || sha256_hex(&data) != chunk.hash {
                let _ = fs::remove_file(&tmp_path);
                return Err(TroveError::Auth(format!(
                    "chunk {} failed verification during finalize",
                    chunk.index
                )));
            }
            full_hasher.update(&data);
            writer.write_all(&data)?;
        }
        writer.flush()?;
        drop(writer);
        let actual = hex::encode(full_hasher.finalize());
        if actual != manifest.content_hash {
            let _ = fs::remove_file(&tmp_path);
            return Err(TroveError::Auth(format!(
                "assembled file hash {actual} does not match {}",
                manifest.content_hash
            )));
        }
        fs::rename(&tmp_path, self.blob_path(&manifest.content_hash)?)?;
        let _ = fs::remove_dir_all(self.partial_dir(&manifest.content_hash)?);
        Ok(manifest.content_hash.clone())
    }
}

fn atomic_write(path: &Path, bytes: &[u8]) -> Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let tmp = path.with_extension(format!("{}.tmp", random_hex(6)));
    {
        let mut f = File::create(&tmp)?;
        f.write_all(bytes)?;
        f.sync_all()?;
    }
    fs::rename(&tmp, path)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn store() -> (tempfile::TempDir, BlobStore) {
        let dir = tempfile::tempdir().unwrap();
        let store = BlobStore::open(dir.path().join("store")).unwrap();
        (dir, store)
    }

    #[test]
    fn imports_chunks_and_reads_back() {
        let (_dir, store) = store();
        let data: Vec<u8> = (0..10_000u32).map(|i| (i % 251) as u8).collect();
        let imported = store
            .import_reader_with_chunk_size(&data[..], 1024)
            .unwrap();
        assert_eq!(imported.manifest.chunks.len(), 10);
        assert_eq!(imported.manifest.size, data.len() as u64);
        assert_eq!(imported.content_hash, sha256_hex(&data));
        assert!(!imported.deduped);
        assert!(store.has_blob(&imported.content_hash));

        let stored_manifest = store.get_manifest(&imported.manifest_hash).unwrap();
        assert_eq!(stored_manifest, imported.manifest);
        for (i, _) in imported.manifest.chunks.iter().enumerate() {
            let expected = &data[i * 1024..((i + 1) * 1024).min(data.len())];
            assert_eq!(
                store.read_chunk(&stored_manifest, i as u32).unwrap(),
                expected
            );
        }
        assert_eq!(store.read_blob(&imported.content_hash).unwrap(), data);

        let again = store
            .import_reader_with_chunk_size(&data[..], 1024)
            .unwrap();
        assert!(again.deduped);
        assert_eq!(again.manifest_hash, imported.manifest_hash);
    }

    #[test]
    fn empty_file_is_valid() {
        let (_dir, store) = store();
        let imported = store.import_reader_with_chunk_size(&[][..], 1024).unwrap();
        assert_eq!(imported.manifest.chunks.len(), 0);
        assert_eq!(imported.content_hash, sha256_hex(b""));
        assert!(store.has_blob(&imported.content_hash));
    }

    #[test]
    fn partial_transfer_rejects_corruption_and_resumes() {
        let (_dir, store) = store();
        let data: Vec<u8> = (0..5000u32).map(|i| (i % 239) as u8).collect();
        let imported = store
            .import_reader_with_chunk_size(&data[..], 1024)
            .unwrap();
        let manifest = imported.manifest.clone();
        // simulate a receiver that doesn't have the blob yet
        store.remove_blob(&imported.content_hash).unwrap();
        assert!(!store.has_blob(&imported.content_hash));

        let m = manifest.clone();
        let chunks: Vec<Vec<u8>> = (0..m.chunks.len())
            .map(|i| {
                let start = i * 1024;
                let end = ((i + 1) * 1024).min(data.len());
                data[start..end].to_vec()
            })
            .collect();
        let mut bad = chunks[1].clone();
        bad[0] ^= 0xff;
        assert!(store.store_partial_chunk(&m, 1, &bad).is_err());
        store.store_partial_chunk(&m, 0, &chunks[0]).unwrap();
        store.store_partial_chunk(&m, 1, &chunks[1]).unwrap();
        assert_eq!(store.missing_chunks(&m).unwrap().len(), 3);
        assert!(matches!(
            store.finalize_partial(&m),
            Err(TroveError::MissingChunks(_))
        ));
        // A restarted process still sees the chunks from disk.
        let reopened = BlobStore::open(store.root()).unwrap();
        assert_eq!(reopened.missing_chunks(&m).unwrap().len(), 3);
        for (i, chunk) in chunks.iter().enumerate().skip(2) {
            reopened.store_partial_chunk(&m, i as u32, chunk).unwrap();
        }
        reopened.finalize_partial(&m).unwrap();
        assert!(reopened.has_blob(&m.content_hash));
        assert_eq!(reopened.read_blob(&m.content_hash).unwrap(), data);
    }

    #[test]
    fn tampered_manifest_is_rejected() {
        let (_dir, store) = store();
        let imported = store
            .import_reader_with_chunk_size(&b"hello world"[..], 4)
            .unwrap();
        let path = store.manifest_path(&imported.manifest_hash).unwrap();
        let mut bytes = fs::read(&path).unwrap();
        let last = bytes.len() - 1;
        bytes[last] ^= 0x01;
        fs::write(&path, bytes).unwrap();
        assert!(store.get_manifest(&imported.manifest_hash).is_err());
    }
}
