//! The datasets' content hash, as `src/engine/store/datasets.ts`'s `hashOf`: the value written with
//! every object's keys sorted, then `<UTF-16 length in base 36>-<cyrb53 in base 36>`. Same content,
//! same hash, in either engine, so an Electron install's saved data opens as is.

use crate::json::write_sorted;
use serde::Serialize;
use serde_json::Value;

/// `hashOf(value)` of a parsed JSON value. The sorted JSON goes straight into the hash as it's written,
/// never held as a string.
pub fn hash_of(value: &Value) -> String {
    let mut hash = Cyrb53::default();
    write_sorted(&mut hash, value);
    hash.finish()
}

/// `hashOf(value)` of anything serde can write.
pub fn hash_of_serialize<T: Serialize + ?Sized>(value: &T) -> serde_json::Result<String> {
    Ok(hash_of(&serde_json::to_value(value)?))
}

/// cyrb53 (bryc's public-domain string hash) over the UTF-16 code units of what's written into it, and
/// how many there were.
struct Cyrb53 {
    h1: u32,
    h2: u32,
    units: u64,
}

impl Default for Cyrb53 {
    fn default() -> Self {
        Self {
            h1: 0xdeadbeef,
            h2: 0x41c6ce57,
            units: 0,
        }
    }
}

impl Cyrb53 {
    #[inline]
    fn unit(&mut self, ch: u16) {
        self.h1 = (self.h1 ^ ch as u32).wrapping_mul(2654435761);
        self.h2 = (self.h2 ^ ch as u32).wrapping_mul(1597334677);
        self.units += 1;
    }

    /// `<UTF-16 length in base 36>-<cyrb53 in base 36>`.
    fn finish(self) -> String {
        let (mut h1, mut h2) = (self.h1, self.h2);
        h1 =
            (h1 ^ (h1 >> 16)).wrapping_mul(2246822507) ^ (h2 ^ (h2 >> 13)).wrapping_mul(3266489909);
        h2 =
            (h2 ^ (h2 >> 16)).wrapping_mul(2246822507) ^ (h1 ^ (h1 >> 13)).wrapping_mul(3266489909);
        format!(
            "{}-{}",
            base36(self.units),
            base36(4294967296 * (2097151 & h2 as u64) + h1 as u64)
        )
    }
}

impl std::fmt::Write for Cyrb53 {
    fn write_str(&mut self, s: &str) -> std::fmt::Result {
        if s.is_ascii() {
            for &b in s.as_bytes() {
                self.unit(b as u16);
            }
        } else {
            for unit in s.encode_utf16() {
                self.unit(unit);
            }
        }
        Ok(())
    }

    fn write_char(&mut self, c: char) -> std::fmt::Result {
        let mut buf = [0u16; 2];
        for &unit in c.encode_utf16(&mut buf).iter() {
            self.unit(unit);
        }
        Ok(())
    }
}

fn base36(mut n: u64) -> String {
    const DIGITS: &[u8; 36] = b"0123456789abcdefghijklmnopqrstuvwxyz";
    if n == 0 {
        return "0".into();
    }
    let mut out = Vec::new();
    while n > 0 {
        out.push(DIGITS[(n % 36) as usize]);
        n /= 36;
    }
    out.reverse();
    String::from_utf8(out).expect("ascii")
}
