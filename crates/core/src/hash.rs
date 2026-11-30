//! The datasets' content hash, as `src/engine/store/datasets.ts`'s `hashOf`: the value written with
//! every object's keys sorted, then `<UTF-16 length in base 36>-<cyrb53 in base 36>`. Same content,
//! same hash, in either engine, so an Electron install's saved data opens as is.

use crate::json::stringify_sorted;
use serde::Serialize;
use serde_json::Value;

/// `hashOf(value)` of a parsed JSON value.
pub fn hash_of(value: &Value) -> String {
    let units: Vec<u16> = stringify_sorted(value).encode_utf16().collect();
    format!("{}-{}", base36(units.len() as u64), cyrb53(&units))
}

/// `hashOf(value)` of anything serde can write.
pub fn hash_of_serialize<T: Serialize + ?Sized>(value: &T) -> serde_json::Result<String> {
    Ok(hash_of(&serde_json::to_value(value)?))
}

/// cyrb53 (bryc's public-domain string hash) over UTF-16 code units, as base 36.
fn cyrb53(units: &[u16]) -> String {
    let mut h1: u32 = 0xdeadbeef;
    let mut h2: u32 = 0x41c6ce57;
    for &ch in units {
        h1 = (h1 ^ ch as u32).wrapping_mul(2654435761);
        h2 = (h2 ^ ch as u32).wrapping_mul(1597334677);
    }
    h1 = (h1 ^ (h1 >> 16)).wrapping_mul(2246822507) ^ (h2 ^ (h2 >> 13)).wrapping_mul(3266489909);
    h2 = (h2 ^ (h2 >> 16)).wrapping_mul(2246822507) ^ (h1 ^ (h1 >> 13)).wrapping_mul(3266489909);
    base36(4294967296 * (2097151 & h2 as u64) + h1 as u64)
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
