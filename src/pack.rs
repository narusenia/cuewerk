//! cwpack (REQ-DATA-005, ADR-0016): one release file holding a project's KDL text and every sound file it names,
//! encoded as Ogg Vorbis or FLAC, optionally encrypted with AES-256-CTR. Files inside are addressed as if the
//! pack were the KDL file's folder: `music.cwpack/loop.wav` is the entry the KDL calls `loop.wav`.
//!
//! Layout: a 32-byte header (`CWPK`, version, cipher, nonce), then the index, then the entries. The index and
//! entries are encrypted at their byte offsets, so any range decrypts on its own and streaming can seek.

use std::collections::HashMap;
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use aes::cipher::{KeyIvInit, StreamCipher, StreamCipherSeek};

pub const EXTENSION: &str = "cwpack";
/// The entry holding the KDL text.
pub const PROJECT: &str = "project.kdl";
const MAGIC: &[u8; 4] = b"CWPK";
const VERSION: u32 = 1;
const HEADER: u64 = 32;
/// Starts the (possibly encrypted) index; a wrong key shows here.
const INDEX_MAGIC: &[u8; 8] = b"CWPKINDX";
/// The `light` key. It is public on purpose: `light` only keeps the files from opening in an audio player.
const LIGHT_KEY: [u8; 32] = *b"cuewerk light pack key, readable";

type Aes256Ctr = ctr::Ctr128BE<aes::Aes256>;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Cipher {
    None,
    /// AES with a key built into cuewerk.
    Light,
    /// AES with a key the game passes in.
    Key,
}

impl Cipher {
    pub fn parse(s: &str) -> Option<Cipher> {
        Some(match s {
            "none" => Cipher::None,
            "light" => Cipher::Light,
            "key" => Cipher::Key,
            _ => return None,
        })
    }
}

/// An open pack: its index, and the key to read it.
pub struct Pack {
    path: PathBuf,
    cipher: Cipher,
    key: [u8; 32],
    nonce: [u8; 16],
    entries: HashMap<String, (u64, u64)>,
}

fn crypt(cipher: Cipher, key: &[u8; 32], nonce: &[u8; 16], offset: u64, buf: &mut [u8]) {
    if cipher != Cipher::None {
        let mut c = Aes256Ctr::new(key.into(), nonce.into());
        c.seek(offset);
        c.apply_keystream(buf);
    }
}

/// The name of `path` inside a pack, relative to `dir`: path components joined by `/`.
fn entry_name(path: &Path, dir: &Path) -> Option<String> {
    let rel = path.strip_prefix(dir).ok()?;
    Some(rel.components().map(|c| c.as_os_str().to_string_lossy()).collect::<Vec<_>>().join("/"))
}

impl Pack {
    /// Opens a pack; `key` is needed for packs written with `Cipher::Key`.
    pub fn open(path: &Path, key: Option<[u8; 32]>) -> Result<Pack, String> {
        let err = |e: &dyn std::fmt::Display| format!("{}: {e}", path.display());
        let mut f = File::open(path).map_err(|e| err(&e))?;
        let mut head = [0u8; HEADER as usize];
        f.read_exact(&mut head).map_err(|_| err(&"not a cwpack"))?;
        if &head[..4] != MAGIC {
            return Err(err(&"not a cwpack"));
        }
        let version = u32::from_le_bytes(head[4..8].try_into().unwrap());
        if version != VERSION {
            return Err(err(&format!("cwpack version {version}; this cuewerk reads {VERSION}")));
        }
        let cipher = match head[8] {
            0 => Cipher::None,
            1 => Cipher::Light,
            2 => Cipher::Key,
            _ => return Err(err(&"unknown cipher")),
        };
        let key = match cipher {
            Cipher::Key => key.ok_or_else(|| err(&"the pack is encrypted with a key; set the pack key first"))?,
            _ => LIGHT_KEY,
        };
        let nonce: [u8; 16] = head[16..32].try_into().unwrap();
        let mut rest = vec![];
        f.read_to_end(&mut rest).map_err(|e| err(&e))?;
        // Only the index is needed now; decrypt as much as it can take, checking the magic first.
        let mut magic = [0u8; 12];
        magic.copy_from_slice(rest.get(..12).ok_or_else(|| err(&"truncated"))?);
        crypt(cipher, &key, &nonce, HEADER, &mut magic);
        if &magic[..8] != INDEX_MAGIC {
            return Err(err(&"wrong pack key"));
        }
        let index_len = u32::from_le_bytes(magic[8..12].try_into().unwrap()) as usize;
        let mut index = rest.get(..index_len).ok_or_else(|| err(&"truncated"))?.to_vec();
        crypt(cipher, &key, &nonce, HEADER, &mut index);
        let mut entries = HashMap::new();
        let mut at = 12;
        let take = |at: &mut usize, n: usize| -> Result<&[u8], String> {
            let s = index.get(*at..*at + n).ok_or_else(|| err(&"broken index"))?;
            *at += n;
            Ok(s)
        };
        let count = u32::from_le_bytes(take(&mut at, 4)?.try_into().unwrap());
        for _ in 0..count {
            let n = u16::from_le_bytes(take(&mut at, 2)?.try_into().unwrap()) as usize;
            let name = String::from_utf8(take(&mut at, n)?.to_vec()).map_err(|_| err(&"broken index"))?;
            let off = u64::from_le_bytes(take(&mut at, 8)?.try_into().unwrap());
            let len = u64::from_le_bytes(take(&mut at, 8)?.try_into().unwrap());
            entries.insert(name, (off, len));
        }
        Ok(Pack { path: path.to_path_buf(), cipher, key, nonce, entries })
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn cipher(&self) -> Cipher {
        self.cipher
    }

    fn entry(&self, path: &Path) -> Result<(u64, u64), String> {
        entry_name(path, &self.path).and_then(|n| self.entries.get(&n).copied()).ok_or_else(|| format!("{}: not in the pack", path.display()))
    }

    /// The whole of the entry at `path` (a path under the pack, as for files in a folder).
    pub fn read(pack: &Arc<Pack>, path: &Path) -> Result<Vec<u8>, String> {
        let mut v = vec![];
        Pack::reader(pack, path)?.read_to_end(&mut v).map_err(|e| format!("{}: {e}", path.display()))?;
        Ok(v)
    }

    /// A reader over the entry at `path`, for the decoder.
    pub fn reader(pack: &Arc<Pack>, path: &Path) -> Result<Reader, String> {
        let (start, len) = pack.entry(path)?;
        let mut file = File::open(&pack.path).map_err(|e| format!("{}: {e}", pack.path.display()))?;
        file.seek(SeekFrom::Start(start)).map_err(|e| e.to_string())?;
        Ok(Reader { file, pack: Arc::clone(pack), start, len, pos: 0 })
    }
}

/// One entry of a pack, decrypted as it is read.
pub struct Reader {
    file: File,
    pack: Arc<Pack>,
    start: u64,
    len: u64,
    pos: u64,
}

impl Read for Reader {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        let n = (buf.len() as u64).min(self.len - self.pos) as usize;
        let n = self.file.read(&mut buf[..n])?;
        let p = &self.pack;
        crypt(p.cipher, &p.key, &p.nonce, self.start + self.pos, &mut buf[..n]);
        self.pos += n as u64;
        Ok(n)
    }
}

impl Seek for Reader {
    fn seek(&mut self, to: SeekFrom) -> std::io::Result<u64> {
        let pos = match to {
            SeekFrom::Start(p) => p as i64,
            SeekFrom::Current(d) => self.pos as i64 + d,
            SeekFrom::End(d) => self.len as i64 + d,
        };
        if pos < 0 {
            return Err(std::io::Error::new(std::io::ErrorKind::InvalidInput, "seek before the start"));
        }
        self.pos = (pos as u64).min(self.len);
        self.file.seek(SeekFrom::Start(self.start + self.pos))?;
        Ok(self.pos)
    }
}

impl symphonia::core::io::MediaSource for Reader {
    fn is_seekable(&self) -> bool {
        true
    }
    fn byte_len(&self) -> Option<u64> {
        Some(self.len)
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Codec {
    Vorbis,
    Flac,
}

pub struct Options {
    pub codec: Codec,
    /// Vorbis quality, -0.2 to 1 (0.6 is about 190 kbit/s stereo).
    pub quality: f32,
    pub cipher: Cipher,
    /// Needed with `Cipher::Key`.
    pub key: Option<[u8; 32]>,
}

/// Writes `kdl` and every file it names into the pack `out`. Returns the bytes read and written.
#[cfg(feature = "encode")]
pub fn write(kdl: &Path, out: &Path, opts: &Options) -> Result<(u64, u64), String> {
    let project = crate::data::read_file(kdl).map_err(|e| e.to_string())?;
    let dir = kdl.parent().unwrap_or(Path::new(""));
    let mut entries: Vec<(String, Vec<u8>)> = vec![(PROJECT.into(), std::fs::read(kdl).map_err(|e| e.to_string())?)];
    let mut bytes_in = entries[0].1.len() as u64;
    for f in project.files() {
        let name = entry_name(&f, dir).ok_or_else(|| format!("{}: outside the KDL file's folder", f.display()))?;
        bytes_in += std::fs::metadata(&f).map_err(|e| format!("{}: {e}", f.display()))?.len();
        let (rate, audio) = crate::clip::decode_file(&f)?;
        let data = match opts.codec {
            Codec::Vorbis => encode_vorbis(rate, &audio, opts.quality),
            Codec::Flac => encode_flac(rate, &audio),
        }
        .map_err(|e| format!("{}: {e}", f.display()))?;
        entries.push((name, data));
    }

    let key = match opts.cipher {
        Cipher::Key => opts.key.ok_or("--encrypt key needs a key")?,
        _ => LIGHT_KEY,
    };
    let nonce = {
        use std::hash::{BuildHasher, Hasher};
        let mut n = [0u8; 16];
        for half in n.chunks_mut(8) {
            let mut h = std::collections::hash_map::RandomState::new().build_hasher();
            h.write_u128(std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_nanos());
            half.copy_from_slice(&h.finish().to_le_bytes());
        }
        n
    };
    let index_len = 12 + 4 + entries.iter().map(|(n, _)| 2 + n.len() + 16).sum::<usize>();
    let mut index = Vec::with_capacity(index_len);
    index.extend_from_slice(INDEX_MAGIC);
    index.extend_from_slice(&(index_len as u32).to_le_bytes());
    index.extend_from_slice(&(entries.len() as u32).to_le_bytes());
    let mut off = HEADER + index_len as u64;
    for (n, d) in &entries {
        let n16 = u16::try_from(n.len()).map_err(|_| format!("{n}: name too long"))?;
        index.extend_from_slice(&n16.to_le_bytes());
        index.extend_from_slice(n.as_bytes());
        index.extend_from_slice(&off.to_le_bytes());
        index.extend_from_slice(&(d.len() as u64).to_le_bytes());
        off += d.len() as u64;
    }
    let mut file = Vec::with_capacity(off as usize);
    file.extend_from_slice(MAGIC);
    file.extend_from_slice(&VERSION.to_le_bytes());
    file.push(match opts.cipher {
        Cipher::None => 0,
        Cipher::Light => 1,
        Cipher::Key => 2,
    });
    file.extend_from_slice(&[0; 7]);
    file.extend_from_slice(&nonce);
    file.extend_from_slice(&index);
    for (_, d) in &entries {
        file.extend_from_slice(d);
    }
    crypt(opts.cipher, &key, &nonce, HEADER, &mut file[HEADER as usize..]);
    std::fs::write(out, &file).map_err(|e| format!("{}: {e}", out.display()))?;
    Ok((bytes_in, file.len() as u64))
}

#[cfg(feature = "encode")]
fn encode_vorbis(rate: u32, audio: &[f32], quality: f32) -> Result<Vec<u8>, String> {
    use std::num::{NonZeroU8, NonZeroU32};
    use vorbis_rs::{VorbisBitrateManagementStrategy, VorbisEncoderBuilder};
    let rate = NonZeroU32::new(rate).ok_or("zero sample rate")?;
    let mut enc = VorbisEncoderBuilder::new(rate, NonZeroU8::new(2).unwrap(), Vec::new())
        .map_err(|e| e.to_string())?
        .bitrate_management_strategy(VorbisBitrateManagementStrategy::QualityVbr { target_quality: quality })
        .build()
        .map_err(|e| e.to_string())?;
    let (mut l, mut r) = (vec![], vec![]);
    for block in audio.chunks(4096 * 2) {
        l.clear();
        r.clear();
        for [a, b] in block.as_chunks::<2>().0 {
            l.push(*a);
            r.push(*b);
        }
        enc.encode_audio_block([&l, &r]).map_err(|e| e.to_string())?;
    }
    enc.finish().map_err(|e| e.to_string())
}

#[cfg(feature = "encode")]
fn encode_flac(rate: u32, audio: &[f32]) -> Result<Vec<u8>, String> {
    use flacenc::component::BitRepr;
    use flacenc::error::Verify;
    let samples: Vec<i32> = audio.iter().map(|s| (s.clamp(-1.0, 1.0) * 8_388_607.0).round() as i32).collect();
    let config = flacenc::config::Encoder::default().into_verified().map_err(|e| format!("{e:?}"))?;
    let source = flacenc::source::MemSource::from_samples(&samples, 2, 24, rate as usize);
    let stream = flacenc::encode_with_fixed_block_size(&config, source, config.block_size).map_err(|e| format!("{e:?}"))?;
    let mut sink = flacenc::bitsink::ByteSink::new();
    stream.write(&mut sink).map_err(|e| format!("{e:?}"))?;
    let mut bytes = sink.as_slice().to_vec();
    // flacenc puts the short last block's size in STREAMINFO's minimum block size, which the format leaves out
    // and symphonia then reads as a variable-block stream (and fails). Fixed blocks: minimum = maximum.
    bytes.copy_within(10..12, 8);
    Ok(bytes)
}

