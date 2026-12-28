//! Out of memory is an error, never a crash (#212).
//!
//! A failed allocation aborts the process and loses unsaved work, and macOS hands out memory it
//! does not have, then kills the app. So operations that make large buffers size them first, with
//! checked arithmetic, and ask [`require`] before they allocate or change anything.

use std::cell::Cell;
use std::sync::OnceLock;

use prism_color::PixelFormat;
use prism_geom::{Rect, TILE_SIZE};

use crate::Surface;

/// Below this an estimate is only compared with the limit; above it the allocator is asked too.
const PROBE_BYTES: u64 = 64 << 20;

/// An operation needs more memory than there is. Nothing was allocated or changed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct OutOfMemory {
    pub needed: u64,
}

impl std::fmt::Display for OutOfMemory {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let mb = self.needed.div_ceil(1 << 20);
        f.write_str("not enough memory: this needs about ")?;
        if mb < 1024 {
            write!(f, "{mb} MB")?
        } else {
            write!(f, "{:.1} GB", mb as f64 / 1024.0)?
        }
        f.write_str(". Close other documents or apps, or work on a smaller area or size, and try again")
    }
}

impl std::error::Error for OutOfMemory {}

thread_local! {
    static TEST_LIMIT: Cell<Option<u64>> = const { Cell::new(None) };
}

/// The most one operation may allocate: this machine's physical memory (no limit when unknown).
pub fn limit() -> u64 {
    TEST_LIMIT.with(Cell::get).or_else(physical_memory).unwrap_or(u64::MAX)
}

/// Runs `f` with [`limit`] lowered to `bytes` on this thread, so tests can make any operation run
/// out of memory. For tests only.
#[doc(hidden)]
pub fn with_limit<R>(bytes: u64, f: impl FnOnce() -> R) -> R {
    struct Restore(Option<u64>);
    impl Drop for Restore {
        fn drop(&mut self) {
            TEST_LIMIT.with(|l| l.set(self.0));
        }
    }
    let _restore = Restore(TEST_LIMIT.with(|l| l.replace(Some(bytes))));
    f()
}

/// Checks that `bytes` more can be allocated.
pub fn require(bytes: u64) -> Result<(), OutOfMemory> {
    let refused = OutOfMemory { needed: bytes };
    if bytes > limit() {
        return Err(refused);
    }
    if bytes >= PROBE_BYTES {
        let mut probe: Vec<u8> = Vec::new();
        usize::try_from(bytes).ok().and_then(|n| probe.try_reserve_exact(n).ok()).ok_or(refused)?;
        std::hint::black_box(&probe);
    }
    Ok(())
}

/// Bytes of a `w` × `h` buffer with `bytes_per_pixel` (saturating).
pub fn buffer_bytes(w: u32, h: u32, bytes_per_pixel: usize) -> u64 {
    u64::from(w).saturating_mul(u64::from(h)).saturating_mul(bytes_per_pixel as u64)
}

/// Bytes of an `f32` working copy of `r` with the channels of `format` (saturating).
pub fn float_bytes(r: Rect, format: &PixelFormat) -> u64 {
    buffer_bytes(r.width(), r.height(), format.channels() * 4)
}

/// Bytes of the tiles `r` touches in a surface of `format` (saturating).
pub fn tile_bytes(r: Rect, format: &PixelFormat) -> u64 {
    if r.is_empty() {
        return 0;
    }
    let tiles = |a: i32, b: i32| (i64::from(b) - 1).div_euclid(i64::from(TILE_SIZE)) - i64::from(a).div_euclid(i64::from(TILE_SIZE)) + 1;
    let n = u64::try_from(tiles(r.x0, r.x1).saturating_mul(tiles(r.y0, r.y1))).unwrap_or(0);
    n.saturating_mul(buffer_bytes(TILE_SIZE as u32, TILE_SIZE as u32, format.bytes_per_pixel()))
}

/// Bytes the tiles of `s` hold.
pub fn surface_bytes(s: &Surface) -> u64 {
    (s.tile_count() as u64).saturating_mul(buffer_bytes(TILE_SIZE as u32, TILE_SIZE as u32, s.format().bytes_per_pixel()))
}

/// Physical memory of this machine in bytes, if known. `PRISM_RAM_MB` overrides it (to
/// simulate a smaller machine).
pub fn physical_memory() -> Option<u64> {
    static RAM: OnceLock<Option<u64>> = OnceLock::new();
    *RAM.get_or_init(|| {
        if let Some(mb) = std::env::var("PRISM_RAM_MB").ok().and_then(|v| v.trim().parse::<u64>().ok()) {
            return mb.checked_mul(1 << 20);
        }
        detect_physical_memory()
    })
}

#[cfg(target_os = "macos")]
fn detect_physical_memory() -> Option<u64> {
    let out = std::process::Command::new("/usr/sbin/sysctl").args(["-n", "hw.memsize"]).output().ok()?;
    String::from_utf8(out.stdout).ok()?.trim().parse().ok()
}

#[cfg(target_os = "linux")]
fn detect_physical_memory() -> Option<u64> {
    let info = std::fs::read_to_string("/proc/meminfo").ok()?;
    let kb: u64 = info.lines().find_map(|l| l.strip_prefix("MemTotal:"))?.trim().trim_end_matches("kB").trim().parse().ok()?;
    kb.checked_mul(1024)
}

#[cfg(target_os = "freebsd")]
fn detect_physical_memory() -> Option<u64> {
    let out = std::process::Command::new("/sbin/sysctl").args(["-n", "hw.physmem"]).output().ok()?;
    String::from_utf8(out.stdout).ok()?.trim().parse().ok()
}

#[cfg(not(any(target_os = "macos", target_os = "linux", target_os = "freebsd")))]
fn detect_physical_memory() -> Option<u64> {
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn refuses_what_does_not_fit() {
        assert_eq!(require(0), Ok(()));
        assert_eq!(with_limit(100, || (require(100), require(101))), (Ok(()), Err(OutOfMemory { needed: 101 })));
        // The allocator is asked for what the limit would allow.
        assert!(with_limit(u64::MAX, || require(u64::MAX / 4)).is_err());
        assert!(physical_memory().is_none_or(|b| b >= 256 << 20));
        let e = OutOfMemory { needed: 3 << 30 }.to_string();
        assert!(e.contains("not enough memory") && e.contains("3.0 GB"), "{e}");
        assert!(OutOfMemory { needed: 1 }.to_string().contains("1 MB"));
    }

    #[test]
    fn estimates_match_real_surfaces_and_saturate() {
        let mut s = Surface::new(PixelFormat::RGBA8);
        let r = Rect::new(-1, 0, 257, 256);
        s.fill_rect(r, &[1.0; 4]);
        assert_eq!(s.tile_count(), 3);
        assert_eq!(tile_bytes(r, &s.format()), surface_bytes(&s));
        assert_eq!(tile_bytes(Rect::EMPTY, &s.format()), 0);
        assert!(tile_bytes(Rect::new(i32::MIN, i32::MIN, i32::MAX, i32::MAX), &s.format()) > 1 << 60);
        assert_eq!(buffer_bytes(u32::MAX, u32::MAX, 64), u64::MAX);
    }
}
