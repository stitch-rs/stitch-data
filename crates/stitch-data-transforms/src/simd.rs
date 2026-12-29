//! Hardware-accelerated SIMD kernels and CPU feature detection for `#![no_std]`.
//!
//! Provides AVX2/SSE-accelerated kernels for delta encoding/decoding and bit-packing
//! transformations with automatic CPU feature detection and safe zero-cost dispatch.

pub use stitch_data_core::simd::has_avx2;

#[cfg(target_arch = "x86_64")]
pub mod x86 {
    use core::arch::x86_64::*;

    /// Vectorized in-place delta encoding for `u32` slice using register shifts.
    ///
    /// # Safety
    /// Caller must ensure AVX2 target feature is supported on the host CPU.
    #[target_feature(enable = "avx2")]
    pub unsafe fn delta_encode_u32_avx2(slice: &mut [u32]) {
        if slice.len() <= 1 {
            return;
        }

        let len = slice.len();
        let ptr = slice.as_mut_ptr();
        let mut i = 1;
        // SAFETY: slice.len() > 1 verified above.
        let mut prev = unsafe { *ptr };

        // SAFETY: Pointer arithmetic and SIMD loads/stores are bounded within slice length.
        unsafe {
            // Process in 8-element unrolled blocks (two 128-bit vector registers)
            while i + 8 <= len {
                let r0 = _mm_loadu_si128(ptr.add(i) as *const __m128i);
                let p0 = _mm_or_si128(_mm_slli_si128(r0, 4), _mm_cvtsi32_si128(prev as i32));
                let d0 = _mm_sub_epi32(r0, p0);
                let mid_prev = _mm_extract_epi32(r0, 3) as u32;

                let r1 = _mm_loadu_si128(ptr.add(i + 4) as *const __m128i);
                let p1 = _mm_or_si128(_mm_slli_si128(r1, 4), _mm_cvtsi32_si128(mid_prev as i32));
                let d1 = _mm_sub_epi32(r1, p1);
                prev = _mm_extract_epi32(r1, 3) as u32;

                _mm_storeu_si128(ptr.add(i) as *mut __m128i, d0);
                _mm_storeu_si128(ptr.add(i + 4) as *mut __m128i, d1);

                i += 8;
            }

            // Process 4-element block
            while i + 4 <= len {
                let r0 = _mm_loadu_si128(ptr.add(i) as *const __m128i);
                let p0 = _mm_or_si128(_mm_slli_si128(r0, 4), _mm_cvtsi32_si128(prev as i32));
                let d0 = _mm_sub_epi32(r0, p0);
                prev = _mm_extract_epi32(r0, 3) as u32;

                _mm_storeu_si128(ptr.add(i) as *mut __m128i, d0);
                i += 4;
            }

            // Scalar remainder
            while i < len {
                let current = *ptr.add(i);
                *ptr.add(i) = current.wrapping_sub(prev);
                prev = current;
                i += 1;
            }
        }
    }

    /// AVX2/SSE-accelerated in-place delta decoding (prefix sum) for `u32` slice.
    ///
    /// # Safety
    /// Caller must ensure AVX2 target feature is supported on the host CPU.
    #[target_feature(enable = "avx2")]
    pub unsafe fn delta_decode_u32_avx2(slice: &mut [u32]) {
        if slice.len() <= 1 {
            return;
        }

        let len = slice.len();
        let ptr = slice.as_mut_ptr();
        let mut i = 1;
        // SAFETY: slice.len() > 1 verified above.
        let mut prev = unsafe { *ptr };

        // SAFETY: Pointer arithmetic and SIMD loads/stores are bounded within slice length.
        unsafe {
            // Process in 8-element blocks using 128-bit Kogge-Stone parallel scan cascade
            while i + 8 <= len {
                // Lower 4 elements (i .. i+4)
                let mut v0 = _mm_loadu_si128(ptr.add(i) as *const __m128i);
                let s1 = _mm_slli_si128(v0, 4);
                v0 = _mm_add_epi32(v0, s1);
                let s2 = _mm_slli_si128(v0, 8);
                v0 = _mm_add_epi32(v0, s2);
                v0 = _mm_add_epi32(v0, _mm_set1_epi32(prev as i32));
                _mm_storeu_si128(ptr.add(i) as *mut __m128i, v0);

                let mid_prev = _mm_extract_epi32(v0, 3) as u32;

                // Upper 4 elements (i+4 .. i+8)
                let mut v1 = _mm_loadu_si128(ptr.add(i + 4) as *const __m128i);
                let s3 = _mm_slli_si128(v1, 4);
                v1 = _mm_add_epi32(v1, s3);
                let s4 = _mm_slli_si128(v1, 8);
                v1 = _mm_add_epi32(v1, s4);
                v1 = _mm_add_epi32(v1, _mm_set1_epi32(mid_prev as i32));
                _mm_storeu_si128(ptr.add(i + 4) as *mut __m128i, v1);

                prev = _mm_extract_epi32(v1, 3) as u32;
                i += 8;
            }

            // Process remaining 4-element block
            while i + 4 <= len {
                let mut v0 = _mm_loadu_si128(ptr.add(i) as *const __m128i);
                let s1 = _mm_slli_si128(v0, 4);
                v0 = _mm_add_epi32(v0, s1);
                let s2 = _mm_slli_si128(v0, 8);
                v0 = _mm_add_epi32(v0, s2);
                v0 = _mm_add_epi32(v0, _mm_set1_epi32(prev as i32));
                _mm_storeu_si128(ptr.add(i) as *mut __m128i, v0);

                prev = _mm_extract_epi32(v0, 3) as u32;
                i += 4;
            }

            // Scalar remainder
            while i < len {
                let restored = prev.wrapping_add(*ptr.add(i));
                *ptr.add(i) = restored;
                prev = restored;
                i += 1;
            }
        }
    }

    /// AVX2-accelerated zero-extension unpacking of 8-bit integers to `u32`.
    ///
    /// # Safety
    /// - Caller must ensure AVX2 target feature is supported on the host CPU.
    /// - Caller must guarantee `src.len() >= dst.len()`.
    #[target_feature(enable = "avx2")]
    pub unsafe fn unpack_8bit_avx2(src: &[u8], dst: &mut [u32]) {
        assert!(src.len() >= dst.len(), "src slice shorter than dst slice");
        let count = dst.len();
        let src_ptr = src.as_ptr();
        let dst_ptr = dst.as_mut_ptr();
        let mut i = 0;

        // SAFETY: Bounds verified above: src.len() >= count and dst.len() == count.
        unsafe {
            // Process 16 elements (64 bytes of output) per iteration
            while i + 16 <= count {
                let chunk0 = _mm_loadl_epi64(src_ptr.add(i) as *const __m128i);
                let chunk1 = _mm_loadl_epi64(src_ptr.add(i + 8) as *const __m128i);

                let v0 = _mm256_cvtepu8_epi32(chunk0);
                let v1 = _mm256_cvtepu8_epi32(chunk1);

                _mm256_storeu_si256(dst_ptr.add(i) as *mut __m256i, v0);
                _mm256_storeu_si256(dst_ptr.add(i + 8) as *mut __m256i, v1);
                i += 16;
            }

            while i + 8 <= count {
                let chunk = _mm_loadl_epi64(src_ptr.add(i) as *const __m128i);
                let v = _mm256_cvtepu8_epi32(chunk);
                _mm256_storeu_si256(dst_ptr.add(i) as *mut __m256i, v);
                i += 8;
            }

            while i < count {
                *dst_ptr.add(i) = *src_ptr.add(i) as u32;
                i += 1;
            }
        }
    }

    /// AVX2-accelerated zero-extension unpacking of 16-bit integers to `u32`.
    ///
    /// # Safety
    /// - Caller must ensure AVX2 target feature is supported on the host CPU.
    /// - Caller must guarantee `src.len() >= dst.len() * 2`.
    #[target_feature(enable = "avx2")]
    pub unsafe fn unpack_16bit_avx2(src: &[u8], dst: &mut [u32]) {
        assert!(src.len() >= dst.len() * 2, "src slice shorter than dst * 2");
        let count = dst.len();
        let src_ptr = src.as_ptr();
        let dst_ptr = dst.as_mut_ptr();
        let mut i = 0;

        // SAFETY: Bounds verified above: src.len() >= count * 2 and dst.len() == count.
        unsafe {
            // Process 16 elements (64 bytes of output) per iteration
            while i + 16 <= count {
                let chunk0 = _mm_loadu_si128(src_ptr.add(i * 2) as *const __m128i);
                let chunk1 = _mm_loadu_si128(src_ptr.add((i + 8) * 2) as *const __m128i);

                let v0 = _mm256_cvtepu16_epi32(chunk0);
                let v1 = _mm256_cvtepu16_epi32(chunk1);

                _mm256_storeu_si256(dst_ptr.add(i) as *mut __m256i, v0);
                _mm256_storeu_si256(dst_ptr.add(i + 8) as *mut __m256i, v1);
                i += 16;
            }

            while i + 8 <= count {
                let chunk = _mm_loadu_si128(src_ptr.add(i * 2) as *const __m128i);
                let v = _mm256_cvtepu16_epi32(chunk);
                _mm256_storeu_si256(dst_ptr.add(i) as *mut __m256i, v);
                i += 8;
            }

            while i < count {
                let b0 = *src.as_ptr().add(i * 2) as u32;
                let b1 = *src.as_ptr().add(i * 2 + 1) as u32;
                *dst_ptr.add(i) = b0 | (b1 << 8);
                i += 1;
            }
        }
    }

    /// AVX2 non-temporal (`vmovntdq` / `_mm256_stream_si256`) zero-extension unpacking of 8-bit integers to `u32`.
    ///
    /// Bypasses L1/L2 cache write-allocation (RFO) on large streaming writes.
    ///
    /// # Safety
    /// - Caller must ensure AVX2 target feature is supported on the host CPU.
    /// - Caller must guarantee `src.len() >= dst.len()`.
    #[target_feature(enable = "avx2")]
    pub unsafe fn unpack_8bit_avx2_nt(src: &[u8], dst: &mut [u32]) {
        assert!(src.len() >= dst.len(), "src slice shorter than dst slice");
        let count = dst.len();
        let src_ptr = src.as_ptr();
        let dst_ptr = dst.as_mut_ptr();
        let mut i = 0;

        // SAFETY: Bounds verified above: src.len() >= count and dst.len() == count.
        // `_mm256_stream_si256` requires 32-byte alignment, established by the scalar prologue.
        unsafe {
            while i < count && !(dst_ptr.add(i) as usize).is_multiple_of(32) {
                *dst_ptr.add(i) = *src_ptr.add(i) as u32;
                i += 1;
            }

            // Process 16 elements (64 bytes = 1 full cache line) per iteration using streaming stores
            while i + 16 <= count {
                let chunk0 = _mm_loadl_epi64(src_ptr.add(i) as *const __m128i);
                let chunk1 = _mm_loadl_epi64(src_ptr.add(i + 8) as *const __m128i);

                let v0 = _mm256_cvtepu8_epi32(chunk0);
                let v1 = _mm256_cvtepu8_epi32(chunk1);

                _mm256_stream_si256(dst_ptr.add(i) as *mut __m256i, v0);
                _mm256_stream_si256(dst_ptr.add(i + 8) as *mut __m256i, v1);
                i += 16;
            }

            while i + 8 <= count {
                let chunk = _mm_loadl_epi64(src_ptr.add(i) as *const __m128i);
                let v = _mm256_cvtepu8_epi32(chunk);
                _mm256_stream_si256(dst_ptr.add(i) as *mut __m256i, v);
                i += 8;
            }

            // Order non-temporal stores before subsequent reads/scalar epilogue
            _mm_sfence();

            while i < count {
                *dst_ptr.add(i) = *src_ptr.add(i) as u32;
                i += 1;
            }
        }
    }

    /// AVX2 non-temporal (`vmovntdq` / `_mm256_stream_si256`) zero-extension unpacking of 16-bit integers to `u32`.
    ///
    /// Bypasses L1/L2 cache write-allocation (RFO) on large streaming writes.
    ///
    /// # Safety
    /// - Caller must ensure AVX2 target feature is supported on the host CPU.
    /// - Caller must guarantee `src.len() >= dst.len() * 2`.
    #[target_feature(enable = "avx2")]
    pub unsafe fn unpack_16bit_avx2_nt(src: &[u8], dst: &mut [u32]) {
        assert!(src.len() >= dst.len() * 2, "src slice shorter than dst * 2");
        let count = dst.len();
        let src_ptr = src.as_ptr();
        let dst_ptr = dst.as_mut_ptr();
        let mut i = 0;

        // SAFETY: Bounds verified above: src.len() >= count * 2 and dst.len() == count.
        // `_mm256_stream_si256` requires 32-byte alignment, established by the scalar prologue.
        unsafe {
            while i < count && !(dst_ptr.add(i) as usize).is_multiple_of(32) {
                let b0 = *src_ptr.add(i * 2) as u32;
                let b1 = *src_ptr.add(i * 2 + 1) as u32;
                *dst_ptr.add(i) = b0 | (b1 << 8);
                i += 1;
            }

            while i + 16 <= count {
                let chunk0 = _mm_loadu_si128(src_ptr.add(i * 2) as *const __m128i);
                let chunk1 = _mm_loadu_si128(src_ptr.add((i + 8) * 2) as *const __m128i);

                let v0 = _mm256_cvtepu16_epi32(chunk0);
                let v1 = _mm256_cvtepu16_epi32(chunk1);

                _mm256_stream_si256(dst_ptr.add(i) as *mut __m256i, v0);
                _mm256_stream_si256(dst_ptr.add(i + 8) as *mut __m256i, v1);
                i += 16;
            }

            while i + 8 <= count {
                let chunk = _mm_loadu_si128(src_ptr.add(i * 2) as *const __m128i);
                let v = _mm256_cvtepu16_epi32(chunk);
                _mm256_stream_si256(dst_ptr.add(i) as *mut __m256i, v);
                i += 8;
            }

            _mm_sfence();

            while i < count {
                let b0 = *src_ptr.add(i * 2) as u32;
                let b1 = *src_ptr.add(i * 2 + 1) as u32;
                *dst_ptr.add(i) = b0 | (b1 << 8);
                i += 1;
            }
        }
    }
}

#[cfg(target_arch = "aarch64")]
pub mod aarch64 {
    use core::arch::aarch64::*;
    use core::arch::asm;

    /// Stores two 128-bit NEON vectors (32 bytes) with a non-temporal cache-bypass hint (`stnp`).
    ///
    /// Stable Rust's `core::arch::aarch64` does not expose a `stnp` intrinsic, so this
    /// minimal `#[inline(always)]` wrapper encapsulates the single instruction cleanly.
    ///
    /// # Safety
    /// `ptr` must be valid for 32 bytes of writes and 16-byte aligned.
    #[inline(always)]
    unsafe fn store_pair_nt_u32x4(ptr: *mut u32, v0: uint32x4_t, v1: uint32x4_t) {
        // SAFETY: Caller guarantees `ptr` is valid, writable for 32 bytes, and 16-byte aligned.
        unsafe {
            asm!(
                "stnp {v0:q}, {v1:q}, [{ptr}]",
                v0 = in(vreg) v0,
                v1 = in(vreg) v1,
                ptr = in(reg) ptr,
                options(nostack, preserves_flags),
            );
        }
    }

    /// NEON temporal (`stp q`) zero-extension unpacking of 8-bit integers to `u32`.
    ///
    /// # Safety
    /// Caller must guarantee `src.len() >= dst.len()`.
    pub unsafe fn unpack_8bit_neon(src: &[u8], dst: &mut [u32]) {
        assert!(src.len() >= dst.len(), "src slice shorter than dst slice");
        let count = dst.len();
        let src_ptr = src.as_ptr();
        let dst_ptr = dst.as_mut_ptr();
        let mut i = 0;

        // SAFETY: Bounds verified above: src.len() >= count and dst.len() == count.
        unsafe {
            while i + 16 <= count {
                let bytes = vld1q_u8(src_ptr.add(i));
                let lo16 = vmovl_u8(vget_low_u8(bytes));
                let hi16 = vmovl_u8(vget_high_u8(bytes));

                let v0 = vmovl_u16(vget_low_u16(lo16));
                let v1 = vmovl_u16(vget_high_u16(lo16));
                let v2 = vmovl_u16(vget_low_u16(hi16));
                let v3 = vmovl_u16(vget_high_u16(hi16));

                vst1q_u32(dst_ptr.add(i), v0);
                vst1q_u32(dst_ptr.add(i + 4), v1);
                vst1q_u32(dst_ptr.add(i + 8), v2);
                vst1q_u32(dst_ptr.add(i + 12), v3);
                i += 16;
            }

            while i < count {
                *dst_ptr.add(i) = *src_ptr.add(i) as u32;
                i += 1;
            }
        }
    }

    /// NEON non-temporal (`stnp q`) zero-extension unpacking of 8-bit integers to `u32`.
    ///
    /// Emits `stnp q, q, [ptr]` to hint cache-bypass on large streaming writes.
    ///
    /// # Safety
    /// Caller must guarantee `src.len() >= dst.len()`.
    pub unsafe fn unpack_8bit_neon_nt(src: &[u8], dst: &mut [u32]) {
        assert!(src.len() >= dst.len(), "src slice shorter than dst slice");
        let count = dst.len();
        let src_ptr = src.as_ptr();
        let dst_ptr = dst.as_mut_ptr();
        let mut i = 0;

        // SAFETY: Bounds verified above: src.len() >= count and dst.len() == count.
        // Scalar prologue aligns `dst_ptr.add(i)` to 16 bytes for optimal `stnp q` pairs.
        unsafe {
            while i < count && !(dst_ptr.add(i) as usize).is_multiple_of(16) {
                *dst_ptr.add(i) = *src_ptr.add(i) as u32;
                i += 1;
            }

            while i + 16 <= count {
                let bytes = vld1q_u8(src_ptr.add(i));
                let lo16 = vmovl_u8(vget_low_u8(bytes));
                let hi16 = vmovl_u8(vget_high_u8(bytes));

                let v0 = vmovl_u16(vget_low_u16(lo16));
                let v1 = vmovl_u16(vget_high_u16(lo16));
                let v2 = vmovl_u16(vget_low_u16(hi16));
                let v3 = vmovl_u16(vget_high_u16(hi16));

                store_pair_nt_u32x4(dst_ptr.add(i), v0, v1);
                store_pair_nt_u32x4(dst_ptr.add(i + 8), v2, v3);
                i += 16;
            }

            while i < count {
                *dst_ptr.add(i) = *src_ptr.add(i) as u32;
                i += 1;
            }
        }
    }

    /// NEON temporal (`stp q`) zero-extension unpacking of 16-bit integers to `u32`.
    ///
    /// # Safety
    /// Caller must guarantee `src.len() >= dst.len() * 2`.
    pub unsafe fn unpack_16bit_neon(src: &[u8], dst: &mut [u32]) {
        assert!(src.len() >= dst.len() * 2, "src slice shorter than dst * 2");
        let count = dst.len();
        let src_ptr = src.as_ptr();
        let dst_ptr = dst.as_mut_ptr();
        let mut i = 0;

        // SAFETY: Bounds verified above: src.len() >= count * 2 and dst.len() == count.
        unsafe {
            while i + 16 <= count {
                let b0 = vld1q_u8(src_ptr.add(i * 2));
                let b1 = vld1q_u8(src_ptr.add((i + 8) * 2));
                let u16_0 = vreinterpretq_u16_u8(b0);
                let u16_1 = vreinterpretq_u16_u8(b1);

                let v0 = vmovl_u16(vget_low_u16(u16_0));
                let v1 = vmovl_u16(vget_high_u16(u16_0));
                let v2 = vmovl_u16(vget_low_u16(u16_1));
                let v3 = vmovl_u16(vget_high_u16(u16_1));

                vst1q_u32(dst_ptr.add(i), v0);
                vst1q_u32(dst_ptr.add(i + 4), v1);
                vst1q_u32(dst_ptr.add(i + 8), v2);
                vst1q_u32(dst_ptr.add(i + 12), v3);
                i += 16;
            }

            while i < count {
                let b0 = *src_ptr.add(i * 2) as u32;
                let b1 = *src_ptr.add(i * 2 + 1) as u32;
                *dst_ptr.add(i) = b0 | (b1 << 8);
                i += 1;
            }
        }
    }

    /// NEON non-temporal (`stnp q`) zero-extension unpacking of 16-bit integers to `u32`.
    ///
    /// # Safety
    /// Caller must guarantee `src.len() >= dst.len() * 2`.
    pub unsafe fn unpack_16bit_neon_nt(src: &[u8], dst: &mut [u32]) {
        assert!(src.len() >= dst.len() * 2, "src slice shorter than dst * 2");
        let count = dst.len();
        let src_ptr = src.as_ptr();
        let dst_ptr = dst.as_mut_ptr();
        let mut i = 0;

        // SAFETY: Bounds verified above: src.len() >= count * 2 and dst.len() == count.
        unsafe {
            while i < count && !(dst_ptr.add(i) as usize).is_multiple_of(16) {
                let b0 = *src_ptr.add(i * 2) as u32;
                let b1 = *src_ptr.add(i * 2 + 1) as u32;
                *dst_ptr.add(i) = b0 | (b1 << 8);
                i += 1;
            }

            while i + 16 <= count {
                let b0 = vld1q_u8(src_ptr.add(i * 2));
                let b1 = vld1q_u8(src_ptr.add((i + 8) * 2));
                let u16_0 = vreinterpretq_u16_u8(b0);
                let u16_1 = vreinterpretq_u16_u8(b1);

                let v0 = vmovl_u16(vget_low_u16(u16_0));
                let v1 = vmovl_u16(vget_high_u16(u16_0));
                let v2 = vmovl_u16(vget_low_u16(u16_1));
                let v3 = vmovl_u16(vget_high_u16(u16_1));

                store_pair_nt_u32x4(dst_ptr.add(i), v0, v1);
                store_pair_nt_u32x4(dst_ptr.add(i + 8), v2, v3);
                i += 16;
            }

            while i < count {
                let b0 = *src_ptr.add(i * 2) as u32;
                let b1 = *src_ptr.add(i * 2 + 1) as u32;
                *dst_ptr.add(i) = b0 | (b1 << 8);
                i += 1;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    extern crate alloc;
    use alloc::vec;

    #[cfg(target_arch = "x86_64")]
    #[test]
    fn test_avx2_nt_matches_temporal_all_alignments() {
        if !super::has_avx2() {
            return;
        }
        for &len in &[0usize, 1, 3, 7, 8, 15, 16, 17, 31, 33, 64, 257, 1024] {
            let src8: alloc::vec::Vec<u8> = (0..len).map(|i| (i * 37 + 13) as u8).collect();
            let src16: alloc::vec::Vec<u8> = (0..len * 2).map(|i| (i * 53 + 7) as u8).collect();

            for offset in 0..8usize {
                let mut ref8 = vec![0xDEAD_BEEFu32; len + offset];
                let mut nt8 = vec![0xDEAD_BEEFu32; len + offset];
                let mut ref16 = vec![0xDEAD_BEEFu32; len + offset];
                let mut nt16 = vec![0xDEAD_BEEFu32; len + offset];

                // SAFETY: AVX2 checked above, slice lengths match.
                unsafe {
                    super::x86::unpack_8bit_avx2(&src8, &mut ref8[offset..]);
                    super::x86::unpack_8bit_avx2_nt(&src8, &mut nt8[offset..]);
                    super::x86::unpack_16bit_avx2(&src16, &mut ref16[offset..]);
                    super::x86::unpack_16bit_avx2_nt(&src16, &mut nt16[offset..]);
                }

                assert_eq!(ref8, nt8, "8-bit mismatch at len={len}, offset={offset}");
                assert_eq!(ref16, nt16, "16-bit mismatch at len={len}, offset={offset}");
            }
        }
    }

    #[cfg(target_arch = "aarch64")]
    #[test]
    fn test_neon_nt_matches_temporal_all_alignments() {
        for &len in &[0usize, 1, 3, 7, 8, 15, 16, 17, 31, 33, 64, 257, 1024] {
            let src8: alloc::vec::Vec<u8> = (0..len).map(|i| (i * 37 + 13) as u8).collect();
            let src16: alloc::vec::Vec<u8> = (0..len * 2).map(|i| (i * 53 + 7) as u8).collect();

            for offset in 0..4usize {
                let mut ref8 = vec![0xDEAD_BEEFu32; len + offset];
                let mut nt8 = vec![0xDEAD_BEEFu32; len + offset];
                let mut ref16 = vec![0xDEAD_BEEFu32; len + offset];
                let mut nt16 = vec![0xDEAD_BEEFu32; len + offset];

                // SAFETY: slice lengths match.
                unsafe {
                    super::aarch64::unpack_8bit_neon(&src8, &mut ref8[offset..]);
                    super::aarch64::unpack_8bit_neon_nt(&src8, &mut nt8[offset..]);
                    super::aarch64::unpack_16bit_neon(&src16, &mut ref16[offset..]);
                    super::aarch64::unpack_16bit_neon_nt(&src16, &mut nt16[offset..]);
                }

                assert_eq!(ref8, nt8, "8-bit mismatch at len={len}, offset={offset}");
                assert_eq!(ref16, nt16, "16-bit mismatch at len={len}, offset={offset}");
            }
        }
    }
}
