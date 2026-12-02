//! The runtime's string hash. Glass doesn't specify one; a runtime written today would use a
//! fast multiply-mix hash with a per-process seed (Go uses AES-based hashing, Rust's
//! hashbrown ecosystem uses foldhash/ahash). This is wyhash (final v4 structure), std-only.
//! The seed is fixed: map iteration is insertion-ordered (§6), so the seed never affects
//! output, and a fixed seed keeps runs reproducible.

const S0: u64 = 0xa076_1d64_78bd_642f;
const S1: u64 = 0xe703_7ed1_a0b4_28db;
const S2: u64 = 0x8ebc_6af0_9c88_c6e3;
const S3: u64 = 0x5899_65cc_7537_4cc3;
const SEED: u64 = 0x2d35_8dcc_aa6c_78a5;

#[inline(always)]
fn mum(a: u64, b: u64) -> (u64, u64) {
    let r = (a as u128).wrapping_mul(b as u128);
    (r as u64, (r >> 64) as u64)
}

#[inline(always)]
fn mix(a: u64, b: u64) -> u64 {
    let (lo, hi) = mum(a, b);
    lo ^ hi
}

#[inline(always)]
fn r8(p: &[u8], i: usize) -> u64 {
    u64::from_le_bytes(p[i..i + 8].try_into().unwrap())
}

#[inline(always)]
fn r4(p: &[u8], i: usize) -> u64 {
    u32::from_le_bytes(p[i..i + 4].try_into().unwrap()) as u64
}

#[inline]
pub fn hash_bytes(p: &[u8]) -> u64 {
    let len = p.len();
    let mut seed = SEED ^ mix(SEED ^ S0, S1);
    let (a, b);
    if len <= 16 {
        if len >= 4 {
            let q = (len >> 3) << 2;
            a = (r4(p, 0) << 32) | r4(p, q);
            b = (r4(p, len - 4) << 32) | r4(p, len - 4 - q);
        } else if len > 0 {
            a = ((p[0] as u64) << 16) | ((p[len >> 1] as u64) << 8) | p[len - 1] as u64;
            b = 0;
        } else {
            a = 0;
            b = 0;
        }
    } else {
        let mut i = len;
        let mut off = 0;
        if i > 48 {
            let mut s1 = seed;
            let mut s2 = seed;
            while i > 48 {
                seed = mix(r8(p, off) ^ S1, r8(p, off + 8) ^ seed);
                s1 = mix(r8(p, off + 16) ^ S2, r8(p, off + 24) ^ s1);
                s2 = mix(r8(p, off + 32) ^ S3, r8(p, off + 40) ^ s2);
                off += 48;
                i -= 48;
            }
            seed ^= s1 ^ s2;
        }
        while i > 16 {
            seed = mix(r8(p, off) ^ S1, r8(p, off + 8) ^ seed);
            i -= 16;
            off += 16;
        }
        a = r8(p, off + i - 16);
        b = r8(p, off + i - 8);
    }
    let (a2, b2) = mum(a ^ S1, b ^ seed);
    mix(a2 ^ S0 ^ len as u64, b2 ^ S1)
}

#[inline]
pub fn hash_int(x: i64) -> u64 {
    mix((x as u64) ^ S0, SEED ^ S1)
}
