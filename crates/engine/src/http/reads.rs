//! The requests that only read although they aren't a GET: what the write wall lets through to a real
//! host in a build without the `real-writes` feature (ADR 0019).
//!
//! The TypeScript engine reads with GET only (checked 2026-12-01: `src/engine/sources/edunex/client.ts`,
//! `six/client.ts`, `itb/client.ts` and `updates.ts` all send GET; every POST, PUT, PATCH and DELETE in
//! `src/engine` is a write: a hand-in, a comment or an upload link in `edunex/hand-in.ts`, the report relay,
//! ntfy, usage counts). So the list is empty. A read that needs a POST joins it here, by method, host and
//! path, with the file it comes from.

/// A read-only request other than GET or HEAD: its method, its host, and its path (no query), where a
/// trailing `*` matches any rest.
#[derive(Debug, Clone, Copy)]
pub struct ReadPost {
    pub method: &'static str,
    pub host: &'static str,
    pub path: &'static str,
    /// Where the TypeScript engine sends it.
    pub from: &'static str,
}

pub const READ_POSTS: &[ReadPost] = &[];

/// Whether `method` to `host` at `path` only reads.
pub fn is_read(method: &str, host: &str, path: &str) -> bool {
    if method.eq_ignore_ascii_case("GET") || method.eq_ignore_ascii_case("HEAD") {
        return true;
    }
    READ_POSTS.iter().any(|read| {
        read.method.eq_ignore_ascii_case(method)
            && read.host.eq_ignore_ascii_case(host)
            && match read.path.strip_suffix('*') {
                Some(prefix) => path.starts_with(prefix),
                None => path == read.path,
            }
    })
}
