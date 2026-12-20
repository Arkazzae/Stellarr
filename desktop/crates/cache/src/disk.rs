//! Optional plaintext cache. Caller supplies a trusted, user-private base
//! directory and checks current channel access before restoring a snapshot.
use super::{Cache, HistoryPage, Message, Scope};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::{HashSet, VecDeque};
use std::fs::{self, DirBuilder, OpenOptions};
use std::io::{self, Read, Write};
#[cfg(unix)]
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt, PermissionsExt};
use std::path::{Path, PathBuf};

const MAX_FILE: u64 = 8 << 20;
const MAX_TOTAL: u64 = 64 << 20;
const MAX_FILES: usize = 50;

#[derive(Serialize, Deserialize)]
struct Record<M, D> {
    cursor: String,
    older: Option<String>,
    rows: Vec<M>,
    deleted: D,
}

// The scope is bound into the checksum and filename. No URL or user
// credentials are stored in the record. A checksum detects accidental
// corruption, not malicious modifications by a local user.
fn prefix(s: &Scope) -> String {
    let identity = serde_json::to_vec(&(&s.origin, &s.user_id, &s.server_id)).unwrap();
    format!("{:x}-", Sha256::digest(identity))
}

fn name(s: &Scope) -> String {
    format!("{}{:x}.cache", prefix(s), Sha256::digest(&s.channel_id))
}

fn directory(base: &Path) -> io::Result<PathBuf> {
    let root = base.join("stellarr-transcripts-v1");
    let mut builder = DirBuilder::new();
    #[cfg(unix)]
    builder.mode(0o700);
    builder.recursive(true).create(&root)?;
    let meta = root.symlink_metadata()?;
    if !meta.is_dir() {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    #[cfg(unix)]
    if meta.permissions().mode() & 0o077 != 0 {
        return Err(io::ErrorKind::PermissionDenied.into());
    }
    Ok(root)
}

fn trim(root: &Path) -> io::Result<()> {
    let mut files = vec![];
    for entry in fs::read_dir(root)? {
        let entry = entry?;
        if entry.file_type()?.is_file()
            && entry.path().extension().is_some_and(|ext| ext == "cache")
        {
            let meta = entry.metadata()?;
            files.push((meta.modified()?, entry.path(), meta.len()));
        }
    }
    files.sort_unstable();
    let mut total = 0;
    for (i, (_, path, size)) in files.into_iter().rev().enumerate() {
        total += size;
        if i >= MAX_FILES || total > MAX_TOTAL {
            fs::remove_file(path)?;
        }
    }
    Ok(())
}

impl Cache {
    pub fn purge(dir: &Path, scope: &Scope) -> io::Result<()> {
        match fs::remove_file(directory(dir)?.join(name(scope))) {
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(()),
            result => result,
        }
    }

    pub fn retain_channels(dir: &Path, scope: &Scope, allowed: &[String]) -> io::Result<()> {
        let prefix = prefix(scope);
        let mut channel = scope.clone();
        let keep: HashSet<_> = allowed
            .iter()
            .map(|id| {
                channel.channel_id.clone_from(id);
                name(&channel)
            })
            .collect();
        for entry in fs::read_dir(directory(dir)?)? {
            let entry = entry?;
            let file = entry.file_name();
            if let Some(key) = file.to_str()
                && key.starts_with(&prefix)
                && (key.ends_with(".cache") || key.ends_with(".tmp"))
                && !keep.contains(key)
            {
                fs::remove_file(entry.path())?;
            }
        }
        Ok(())
    }

    pub fn load(dir: &Path, scope: Scope, capacity: usize) -> io::Result<Self> {
        let mut cache = Self::new(scope, capacity);
        let key = name(cache.scope());
        let path = directory(dir)?.join(&key);
        let invalid = io::ErrorKind::InvalidData;
        match path.symlink_metadata() {
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(cache),
            Ok(meta) if !meta.is_file() || meta.len() > MAX_FILE => return Err(invalid.into()),
            result => {
                result?;
            }
        }
        let mut bytes = vec![];
        fs::File::open(path)?
            .take(MAX_FILE + 1)
            .read_to_end(&mut bytes)?;
        if bytes.len() < 32 || bytes.len() as u64 > MAX_FILE {
            return Err(invalid.into());
        }
        let (checksum, payload) = bytes.split_at(32);
        let digest = Sha256::new()
            .chain_update(key)
            .chain_update(payload)
            .finalize();
        if checksum != &digest[..] {
            return Err(invalid.into());
        }
        let record: Record<Message, VecDeque<String>> = serde_json::from_slice(payload)?;
        if record.rows.len() > 10_000 || record.deleted.len() > 10_000 {
            return Err(invalid.into());
        }
        for id in record.deleted {
            cache.delete(&id);
        }
        if !cache.replace(HistoryPage {
            messages: record.rows,
            next_cursor: record.older,
            sync_cursor: record.cursor,
        }) {
            return Err(invalid.into());
        }
        Ok(cache)
    }

    /// Commit cursor and transcript together. A partial write leaves the
    /// previous snapshot intact. Never persist bootstrap-only state.
    pub fn save(&self, dir: &Path) -> io::Result<()> {
        let Some(cursor) = &self.cursor else {
            return Self::purge(dir, &self.scope);
        };
        let root = directory(dir)?;
        let key = name(&self.scope);
        let record = Record {
            cursor: cursor.clone(),
            older: self.older.clone(),
            rows: self.rows.values().map(AsRef::as_ref).collect(),
            deleted: &self.deletion_order,
        };
        let mut bytes = vec![0; 32];
        let mut writer = Limited(&mut bytes);
        serde_json::to_writer(&mut writer, &record)?;
        let digest = Sha256::new()
            .chain_update(&key)
            .chain_update(&bytes[32..])
            .finalize();
        bytes[..32].copy_from_slice(&digest);
        let tmp = root.join(format!("{key}.{}.tmp", std::process::id()));
        let mut opts = OpenOptions::new();
        #[cfg(unix)]
        opts.mode(0o600);
        let mut file = opts.write(true).create_new(true).open(&tmp)?;
        let result = (|| {
            file.write_all(&bytes)?;
            file.sync_all()?;
            drop(file);
            fs::rename(&tmp, root.join(key))
        })();
        if result.is_err() {
            let _ = fs::remove_file(tmp);
        }
        result?;
        trim(&root)
    }
}

struct Limited<'a>(&'a mut Vec<u8>);
impl Write for Limited<'_> {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        if self.0.len() + buf.len() > MAX_FILE as usize {
            return Err(io::ErrorKind::FileTooLarge.into());
        }
        self.0.extend_from_slice(buf);
        Ok(buf.len())
    }
    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}
