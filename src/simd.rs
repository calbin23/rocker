//! Eight-lane `f32` vectors, blocks of several vectors, and table cells stored in 16 or 32 bits.
//!
//! Uses AVX2/FMA/F16C when the build target has them and plain arrays otherwise.

use std::ops::{Add, AddAssign, Div, Mul, Sub};

pub const LANES: usize = 8;
/// Vectors per [`Block`].
pub const WIDE: usize = 2;
/// Hands per [`Block`].
pub const BLOCK: usize = WIDE * LANES;

/// Sums that are not larger than this count as zero when something is divided by them, as the
/// inverse of an even smaller number may be infinite.
pub const TINY: f32 = 1e-30;

/// Rounds a number of hands up to whole blocks.
pub const fn padded(n: usize) -> usize {
    n.div_ceil(BLOCK) * BLOCK
}

#[cfg(all(target_arch = "x86_64", target_feature = "avx2", target_feature = "fma", target_feature = "f16c"))]
mod imp {
    use std::arch::x86_64::*;

    #[derive(Clone, Copy)]
    #[repr(transparent)]
    pub struct F8(__m256);

    // SAFETY (whole module): it is only compiled when the target has AVX2, FMA and F16C, so
    // the intrinsics are always available. Functions taking pointers state their own needs.
    impl F8 {
        #[inline(always)]
        pub fn splat(x: f32) -> F8 {
            F8(unsafe { _mm256_set1_ps(x) })
        }
        #[inline(always)]
        pub fn zero() -> F8 {
            F8(unsafe { _mm256_setzero_ps() })
        }
        /// # Safety
        /// `p` must be valid for reading 8 `f32`s.
        #[inline(always)]
        pub unsafe fn load(p: *const f32) -> F8 {
            F8(unsafe { _mm256_loadu_ps(p) })
        }
        /// # Safety
        /// `p` must be valid for writing 8 `f32`s.
        #[inline(always)]
        pub unsafe fn store(self, p: *mut f32) {
            unsafe { _mm256_storeu_ps(p, self.0) }
        }
        /// # Safety
        /// `p` must be valid for reading 8 half-precision floats.
        #[inline(always)]
        pub unsafe fn load_half(p: *const u16) -> F8 {
            F8(unsafe { _mm256_cvtph_ps(_mm_loadu_si128(p.cast())) })
        }
        /// # Safety
        /// `p` must be valid for writing 8 half-precision floats.
        #[inline(always)]
        pub unsafe fn store_half(self, p: *mut u16) {
            unsafe { _mm_storeu_si128(p.cast(), _mm256_cvtps_ph::<_MM_FROUND_TO_NEAREST_INT>(self.0)) }
        }
        /// `self * b + c`
        #[inline(always)]
        pub fn mul_add(self, b: F8, c: F8) -> F8 {
            F8(unsafe { _mm256_fmadd_ps(self.0, b.0, c.0) })
        }
        #[inline(always)]
        pub fn max(self, o: F8) -> F8 {
            F8(unsafe { _mm256_max_ps(self.0, o.0) })
        }
        #[inline(always)]
        pub fn min(self, o: F8) -> F8 {
            F8(unsafe { _mm256_min_ps(self.0, o.0) })
        }
        /// Per lane: `if self > 0 { a } else { b }`.
        #[inline(always)]
        pub fn if_positive(self, a: F8, b: F8) -> F8 {
            unsafe {
                let mask = _mm256_cmp_ps::<_CMP_GT_OQ>(self.0, _mm256_setzero_ps());
                F8(_mm256_blendv_ps(b.0, a.0, mask))
            }
        }
        /// Per lane: `if self is negative { a } else { b }`, decided by the sign bit.
        #[inline(always)]
        pub fn if_negative(self, a: F8, b: F8) -> F8 {
            F8(unsafe { _mm256_blendv_ps(b.0, a.0, self.0) })
        }
        #[inline(always)]
        pub fn add_raw(self, o: F8) -> F8 {
            F8(unsafe { _mm256_add_ps(self.0, o.0) })
        }
        #[inline(always)]
        pub fn sub_raw(self, o: F8) -> F8 {
            F8(unsafe { _mm256_sub_ps(self.0, o.0) })
        }
        #[inline(always)]
        pub fn mul_raw(self, o: F8) -> F8 {
            F8(unsafe { _mm256_mul_ps(self.0, o.0) })
        }
        #[inline(always)]
        pub fn div_raw(self, o: F8) -> F8 {
            F8(unsafe { _mm256_div_ps(self.0, o.0) })
        }

        #[inline(always)]
        pub fn transpose(r: [F8; 8]) -> [F8; 8] {
            unsafe {
                let t0 = _mm256_unpacklo_ps(r[0].0, r[1].0);
                let t1 = _mm256_unpackhi_ps(r[0].0, r[1].0);
                let t2 = _mm256_unpacklo_ps(r[2].0, r[3].0);
                let t3 = _mm256_unpackhi_ps(r[2].0, r[3].0);
                let t4 = _mm256_unpacklo_ps(r[4].0, r[5].0);
                let t5 = _mm256_unpackhi_ps(r[4].0, r[5].0);
                let t6 = _mm256_unpacklo_ps(r[6].0, r[7].0);
                let t7 = _mm256_unpackhi_ps(r[6].0, r[7].0);
                let u0 = _mm256_shuffle_ps::<0x44>(t0, t2);
                let u1 = _mm256_shuffle_ps::<0xEE>(t0, t2);
                let u2 = _mm256_shuffle_ps::<0x44>(t1, t3);
                let u3 = _mm256_shuffle_ps::<0xEE>(t1, t3);
                let u4 = _mm256_shuffle_ps::<0x44>(t4, t6);
                let u5 = _mm256_shuffle_ps::<0xEE>(t4, t6);
                let u6 = _mm256_shuffle_ps::<0x44>(t5, t7);
                let u7 = _mm256_shuffle_ps::<0xEE>(t5, t7);
                [
                    F8(_mm256_permute2f128_ps::<0x20>(u0, u4)),
                    F8(_mm256_permute2f128_ps::<0x20>(u1, u5)),
                    F8(_mm256_permute2f128_ps::<0x20>(u2, u6)),
                    F8(_mm256_permute2f128_ps::<0x20>(u3, u7)),
                    F8(_mm256_permute2f128_ps::<0x31>(u0, u4)),
                    F8(_mm256_permute2f128_ps::<0x31>(u1, u5)),
                    F8(_mm256_permute2f128_ps::<0x31>(u2, u6)),
                    F8(_mm256_permute2f128_ps::<0x31>(u3, u7)),
                ]
            }
        }
    }

    /// See the other version.
    ///
    /// # Safety
    /// Every row must be valid for reading 16 numbers, and `j` must be less than that.
    #[inline(always)]
    pub unsafe fn equal_lanes<const N: usize>(rows: [*const u16; N], j: usize) -> u32 {
        unsafe {
            let mut equal = _mm256_set1_epi8(-1);
            for row in rows {
                let wanted = _mm256_set1_epi16(*row.add(j) as i16);
                equal = _mm256_and_si256(equal, _mm256_cmpeq_epi16(_mm256_loadu_si256(row.cast()), wanted));
            }
            _mm256_movemask_epi8(equal) as u32 & 0x5555_5555
        }
    }
}

#[cfg(not(all(target_arch = "x86_64", target_feature = "avx2", target_feature = "fma", target_feature = "f16c")))]
mod imp {
    /// Which of the first sixteen columns equal column `j` in all rows: bit `2 * k` stands for
    /// column `k`, the others are zero.
    ///
    /// # Safety
    /// Each row must hold sixteen readable elements, and `j` must be below sixteen.
    #[inline(always)]
    pub unsafe fn equal_lanes<const N: usize>(rows: [*const u16; N], j: usize) -> u32 {
        let equal = |k: usize| rows.iter().all(|row| unsafe { *row.add(k) == *row.add(j) });
        (0..16).fold(0, |mask, k| mask | (equal(k) as u32) << (2 * k))
    }

    #[derive(Clone, Copy)]
    #[repr(C, align(32))]
    pub struct F8([f32; 8]);

    #[inline(always)]
    fn zip(a: F8, b: F8, f: impl Fn(f32, f32) -> f32) -> F8 {
        F8(std::array::from_fn(|i| f(a.0[i], b.0[i])))
    }

    /// IEEE 754 half to single precision.
    fn half_to_f32(h: u16) -> f32 {
        let sign = ((h & 0x8000) as u32) << 16;
        let magnitude = (h & 0x7FFF) as u32;
        if magnitude >= 0x7C00 {
            return f32::from_bits(sign | 0x7F80_0000 | (magnitude & 0x3FF) << 13);
        }
        // Scaling by 2^112 rebiases the exponent and handles subnormals.
        let v = f32::from_bits(magnitude << 13) * f32::from_bits(0x7780_0000);
        f32::from_bits(v.to_bits() | sign)
    }

    /// Single to half precision, rounding to nearest even.
    fn f32_to_half(x: f32) -> u16 {
        let sign = (x.to_bits() >> 16 & 0x8000) as u16;
        let a = x.abs();
        if a >= 65520.0 {
            return sign | 0x7C00;
        }
        if a < 6.103_515_6e-5 {
            // Subnormal: the integer number of 2^-24 steps, rounded by the FPU.
            return sign | (a * 16_777_216.0).round_ties_even() as u16;
        }
        let bits = a.to_bits() - (112 << 23);
        let (kept, rest) = (bits >> 13, bits & 0x1FFF);
        let up = rest > 0x1000 || rest == 0x1000 && kept & 1 == 1;
        sign | (kept + up as u32) as u16
    }

    // Same contract as the AVX2 version.
    #[allow(clippy::missing_safety_doc)]
    impl F8 {
        #[inline(always)]
        pub fn splat(x: f32) -> F8 {
            F8([x; 8])
        }
        #[inline(always)]
        pub fn zero() -> F8 {
            F8([0.0; 8])
        }
        #[inline(always)]
        pub unsafe fn load(p: *const f32) -> F8 {
            F8(unsafe { p.cast::<[f32; 8]>().read_unaligned() })
        }
        #[inline(always)]
        pub unsafe fn store(self, p: *mut f32) {
            unsafe { p.cast::<[f32; 8]>().write_unaligned(self.0) }
        }
        #[inline(always)]
        pub unsafe fn load_half(p: *const u16) -> F8 {
            F8(unsafe { p.cast::<[u16; 8]>().read_unaligned() }.map(half_to_f32))
        }
        #[inline(always)]
        pub unsafe fn store_half(self, p: *mut u16) {
            unsafe { p.cast::<[u16; 8]>().write_unaligned(self.0.map(f32_to_half)) }
        }
        #[inline(always)]
        pub fn mul_add(self, b: F8, c: F8) -> F8 {
            F8(std::array::from_fn(|i| self.0[i] * b.0[i] + c.0[i]))
        }
        #[inline(always)]
        pub fn max(self, o: F8) -> F8 {
            zip(self, o, |a, b| if a > b { a } else { b })
        }
        #[inline(always)]
        pub fn min(self, o: F8) -> F8 {
            zip(self, o, |a, b| if a < b { a } else { b })
        }
        #[inline(always)]
        pub fn if_positive(self, a: F8, b: F8) -> F8 {
            F8(std::array::from_fn(|i| if self.0[i] > 0.0 { a.0[i] } else { b.0[i] }))
        }
        #[inline(always)]
        pub fn if_negative(self, a: F8, b: F8) -> F8 {
            F8(std::array::from_fn(|i| if self.0[i].is_sign_negative() { a.0[i] } else { b.0[i] }))
        }
        #[inline(always)]
        pub fn add_raw(self, o: F8) -> F8 {
            zip(self, o, |a, b| a + b)
        }
        #[inline(always)]
        pub fn sub_raw(self, o: F8) -> F8 {
            zip(self, o, |a, b| a - b)
        }
        #[inline(always)]
        pub fn mul_raw(self, o: F8) -> F8 {
            zip(self, o, |a, b| a * b)
        }
        #[inline(always)]
        pub fn div_raw(self, o: F8) -> F8 {
            zip(self, o, |a, b| a / b)
        }
        #[inline(always)]
        pub fn transpose(r: [F8; 8]) -> [F8; 8] {
            std::array::from_fn(|i| F8(std::array::from_fn(|j| r[j].0[i])))
        }
    }
}

pub use imp::{F8, equal_lanes};

impl F8 {
    pub fn to_array(self) -> [f32; 8] {
        let mut a = [0.0; 8];
        // SAFETY: `a` holds exactly 8 values.
        unsafe { self.store(a.as_mut_ptr()) };
        a
    }

    #[inline]
    pub fn sum(self) -> f32 {
        self.to_array().iter().sum()
    }
}

impl From<[f32; 8]> for F8 {
    fn from(a: [f32; 8]) -> F8 {
        // SAFETY: `a` holds exactly 8 values.
        unsafe { F8::load(a.as_ptr()) }
    }
}

impl Add for F8 {
    type Output = F8;
    #[inline(always)]
    fn add(self, o: F8) -> F8 {
        self.add_raw(o)
    }
}
impl AddAssign for F8 {
    #[inline(always)]
    fn add_assign(&mut self, o: F8) {
        *self = self.add_raw(o);
    }
}
impl Sub for F8 {
    type Output = F8;
    #[inline(always)]
    fn sub(self, o: F8) -> F8 {
        self.sub_raw(o)
    }
}
impl Mul for F8 {
    type Output = F8;
    #[inline(always)]
    fn mul(self, o: F8) -> F8 {
        self.mul_raw(o)
    }
}
impl Div for F8 {
    type Output = F8;
    #[inline(always)]
    fn div(self, o: F8) -> F8 {
        self.div_raw(o)
    }
}

/// One value for each of [`BLOCK`] hands. Walking a betting tree once per block rather than
/// once per vector spreads the bookkeeping over more hands and gives the CPU independent work
/// to overlap.
#[derive(Clone, Copy)]
#[repr(transparent)]
pub struct Block(pub [F8; WIDE]);

impl Block {
    #[inline(always)]
    pub fn splat(x: f32) -> Block {
        Block([F8::splat(x); WIDE])
    }
    #[inline(always)]
    pub fn zero() -> Block {
        Block([F8::zero(); WIDE])
    }
    #[inline(always)]
    fn zip(self, o: Block, f: impl Fn(F8, F8) -> F8) -> Block {
        Block(std::array::from_fn(|i| f(self.0[i], o.0[i])))
    }
    /// # Safety
    /// `p` must be valid for reading [`BLOCK`] cells.
    #[inline(always)]
    pub unsafe fn load<C: Cell>(p: *const C) -> Block {
        Block(std::array::from_fn(|i| unsafe { C::load(p.add(i * LANES)) }))
    }
    /// # Safety
    /// `p` must be valid for writing [`BLOCK`] cells.
    #[inline(always)]
    pub unsafe fn store<C: Cell>(self, p: *mut C) {
        for (i, v) in self.0.into_iter().enumerate() {
            unsafe { C::store(p.add(i * LANES), v) };
        }
    }
    /// `self * b + c`
    #[inline(always)]
    pub fn mul_add(self, b: Block, c: Block) -> Block {
        Block(std::array::from_fn(|i| self.0[i].mul_add(b.0[i], c.0[i])))
    }
    #[inline(always)]
    pub fn max(self, o: Block) -> Block {
        self.zip(o, F8::max)
    }
    /// Per hand: `if self > 0 { a } else { b }`.
    #[inline(always)]
    pub fn if_positive(self, a: Block, b: Block) -> Block {
        Block(std::array::from_fn(|i| self.0[i].if_positive(a.0[i], b.0[i])))
    }
    /// Per hand: `if self is negative { a } else { b }`, decided by the sign bit.
    #[inline(always)]
    pub fn if_negative(self, a: Block, b: Block) -> Block {
        Block(std::array::from_fn(|i| self.0[i].if_negative(a.0[i], b.0[i])))
    }
    pub fn to_array(self) -> [f32; BLOCK] {
        std::array::from_fn(|i| self.0[i / LANES].to_array()[i % LANES])
    }
    pub fn sum(self) -> f32 {
        self.0.iter().map(|v| v.sum()).sum()
    }
}

/// Copies hand values into blocks.
pub fn to_blocks(values: &[f32]) -> Vec<Block> {
    // SAFETY: every chunk holds exactly one block.
    values.chunks_exact(BLOCK).map(|c| unsafe { Block::load(c.as_ptr()) }).collect()
}

impl Add for Block {
    type Output = Block;
    #[inline(always)]
    fn add(self, o: Block) -> Block {
        self.zip(o, F8::add)
    }
}
impl AddAssign for Block {
    #[inline(always)]
    fn add_assign(&mut self, o: Block) {
        *self = *self + o;
    }
}
impl Sub for Block {
    type Output = Block;
    #[inline(always)]
    fn sub(self, o: Block) -> Block {
        self.zip(o, F8::sub)
    }
}
impl Mul for Block {
    type Output = Block;
    #[inline(always)]
    fn mul(self, o: Block) -> Block {
        self.zip(o, F8::mul)
    }
}
impl Div for Block {
    type Output = Block;
    #[inline(always)]
    fn div(self, o: Block) -> Block {
        self.zip(o, F8::div)
    }
}

/// A number as stored in the solver's tables. All-zero bytes must mean 0.0.
pub trait Cell: Copy + Send + Sync + 'static {
    /// Largest magnitude that can be stored.
    const MAX: f32;
    /// # Safety
    /// `p` must be valid for reading 8 cells.
    unsafe fn load(p: *const Self) -> F8;
    /// # Safety
    /// `p` must be valid for writing 8 cells.
    unsafe fn store(p: *mut Self, v: F8);
}

impl Cell for f32 {
    const MAX: f32 = f32::MAX;
    #[inline(always)]
    unsafe fn load(p: *const f32) -> F8 {
        unsafe { F8::load(p) }
    }
    #[inline(always)]
    unsafe fn store(p: *mut f32, v: F8) {
        unsafe { v.store(p) }
    }
}

/// IEEE half-precision cell. Unlike a scaled 16-bit integer it keeps about three
/// significant digits over nine orders of magnitude, so small regrets survive next to
/// large ones.
#[derive(Clone, Copy, Default)]
#[repr(transparent)]
pub struct Half(pub u16);

// SAFETY: a single integer.
unsafe impl crate::table::Plain for Half {}

impl Cell for Half {
    const MAX: f32 = 65504.0;
    #[inline(always)]
    unsafe fn load(p: *const Half) -> F8 {
        unsafe { F8::load_half(p.cast()) }
    }
    #[inline(always)]
    unsafe fn store(p: *mut Half, v: F8) {
        unsafe { v.store_half(p.cast()) }
    }
}

/// Asks for the cache line at an address, `to_write` if it is going to be changed.
#[inline(always)]
pub fn prefetch<T>(at: *const T, to_write: bool) {
    #[cfg(target_arch = "x86_64")]
    // SAFETY: prefetching has no effect on memory contents and accepts any address.
    unsafe {
        use std::arch::x86_64::*;
        if to_write { _mm_prefetch::<_MM_HINT_ET0>(at.cast()) } else { _mm_prefetch::<_MM_HINT_T0>(at.cast()) }
    }
    #[cfg(not(target_arch = "x86_64"))]
    let _ = (at, to_write);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn transpose_swaps_rows_and_columns() {
        let rows: [F8; 8] = std::array::from_fn(|i| F8::from(std::array::from_fn(|j| (10 * i + j) as f32)));
        for (i, row) in F8::transpose(rows).iter().enumerate() {
            assert_eq!(row.to_array(), std::array::from_fn(|j| (10 * j + i) as f32));
        }
    }

    #[test]
    fn selects() {
        let x = F8::from([-1.0, 0.0, 2.0, -0.0, 5.0, -3.0, 1e-30, 0.0]);
        let (a, b) = (F8::splat(1.0), F8::splat(2.0));
        assert_eq!(x.if_positive(a, b).to_array(), [2.0, 2.0, 1.0, 2.0, 1.0, 2.0, 1.0, 2.0]);
        assert_eq!(x.if_negative(a, b).to_array(), [1.0, 2.0, 2.0, 1.0, 2.0, 1.0, 2.0, 2.0]);
    }

    #[test]
    fn half_precision_keeps_relative_accuracy() {
        for exp in -12..15 {
            let v = F8::from(std::array::from_fn(|i| (1.0 + i as f32 * 0.137) * 2f32.powi(exp) * [1.0, -1.0][i % 2]));
            let mut cells = [Half(0); 8];
            let back = unsafe {
                Half::store(cells.as_mut_ptr(), v);
                Half::load(cells.as_ptr())
            };
            for (a, b) in v.to_array().iter().zip(back.to_array()) {
                assert!((a - b).abs() <= a.abs() * 4.9e-4, "{a} -> {b}");
            }
        }
        let zero = unsafe { Half::load([Half(0); 8].as_ptr()) };
        assert_eq!(zero.to_array(), [0.0; 8]);
    }

    #[test]
    fn equal_columns() {
        let a: [u16; 16] = [1, 2, 1, 1, 3, 2, 1, 65535, 0, 0, 1, 1, 2, 2, 2, 1];
        let b: [u16; 16] = [7, 7, 7, 8, 7, 7, 7, 7, 7, 7, 7, 8, 8, 8, 7, 7];
        for j in 0..16 {
            // SAFETY: both arrays have sixteen elements.
            let mask = unsafe { equal_lanes([a.as_ptr(), b.as_ptr()], j) };
            for k in 0..16 {
                assert_eq!(mask >> (2 * k) & 3, (a[k] == a[j] && b[k] == b[j]) as u32);
            }
        }
    }
}
