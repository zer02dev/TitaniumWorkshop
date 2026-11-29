//! Skrót SHA-256: tożsamość treści.

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::fmt;
use std::io::{self, Read, Write};

/// SHA-256 zapisany jako 64 małe znaki szesnastkowe.
#[derive(Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct Hash(String);

impl Hash {
    pub fn of(bytes: &[u8]) -> Self {
        let mut h = Hasher::new();
        h.update(bytes);
        h.finish()
    }

    /// Liczy skrót strumienia bez wczytywania go do pamięci. Zwraca też rozmiar.
    pub fn of_reader(reader: &mut dyn Read) -> io::Result<(Self, u64)> {
        let mut out = HashingWriter::new(io::sink());
        io::copy(reader, &mut out)?;
        let (_, hash, size) = out.finish();
        Ok((hash, size))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// Początek skrótu do krótkich nazw.
    pub fn short(&self) -> &str {
        &self.0[..8]
    }
}

impl TryFrom<String> for Hash {
    type Error = String;

    fn try_from(s: String) -> Result<Self, String> {
        let ok = s.len() == 64 && s.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'));
        if ok {
            Ok(Self(s))
        } else {
            Err("niepoprawny skrót SHA-256".into())
        }
    }
}

impl From<Hash> for String {
    fn from(h: Hash) -> String {
        h.0
    }
}

impl fmt::Display for Hash {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl fmt::Debug for Hash {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Hash({})", self.short())
    }
}

pub struct Hasher(Sha256);

impl Hasher {
    #[allow(clippy::new_without_default)]
    pub fn new() -> Self {
        Self(Sha256::new())
    }

    pub fn update(&mut self, bytes: &[u8]) {
        self.0.update(bytes);
    }

    /// Dodaje pole z długością, żeby „ab”+„c” i „a”+„bc” dały różne skróty.
    pub fn field(&mut self, bytes: &[u8]) {
        self.update(&(bytes.len() as u64).to_be_bytes());
        self.update(bytes);
    }

    pub fn finish(self) -> Hash {
        use fmt::Write;
        let mut hex = String::with_capacity(64);
        for b in self.0.finalize() {
            let _ = write!(hex, "{b:02x}");
        }
        Hash(hex)
    }
}

/// Przepuszcza dane dalej i liczy ich skrót oraz rozmiar.
pub struct HashingWriter<W> {
    inner: W,
    hasher: Hasher,
    size: u64,
}

impl<W: Write> HashingWriter<W> {
    pub fn new(inner: W) -> Self {
        Self { inner, hasher: Hasher::new(), size: 0 }
    }

    pub fn finish(self) -> (W, Hash, u64) {
        (self.inner, self.hasher.finish(), self.size)
    }
}

impl<W: Write> Write for HashingWriter<W> {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        let n = self.inner.write(buf)?;
        self.hasher.update(&buf[..n]);
        self.size += n as u64;
        Ok(n)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.inner.flush()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn known_hash_and_streaming_agree() {
        let abc = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";
        assert_eq!(Hash::of(b"abc").as_str(), abc);
        assert_eq!(Hash::of_reader(&mut &b"abc"[..]).unwrap(), (Hash::of(b"abc"), 3));
    }

    #[test]
    fn rejects_bad_hashes() {
        for bad in ["", "abc", &"A".repeat(64), &"../".repeat(22)[..64]] {
            assert!(Hash::try_from(bad.to_string()).is_err(), "{bad}");
        }
        assert!(serde_json::from_str::<Hash>("\"zz\"").is_err());
    }

    #[test]
    fn fields_are_unambiguous() {
        let h = |parts: &[&str]| {
            let mut h = Hasher::new();
            parts.iter().for_each(|p| h.field(p.as_bytes()));
            h.finish()
        };
        assert_ne!(h(&["ab", "c"]), h(&["a", "bc"]));
    }
}
