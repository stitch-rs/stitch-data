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

    /// AVX2-accelerated packing of 8-bit `u32` values into contiguous `u8` bytes.
    ///
    /// Processes 32 `u32` elements (128 bytes in -> 32 bytes out) per iteration using
    /// `_mm256_packus_epi32` + `_mm256_packus_epi16` + cross-lane permute.
    ///
    /// # Safety
    /// - Caller must ensure AVX2 target feature is supported on the host CPU.
    /// - Caller must guarantee `dst.len() >= src.len()`.
    /// - Caller guarantees each element fits in `0..=255` (higher bits are masked/saturated).
    #[target_feature(enable = "avx2")]
    pub unsafe fn pack_8bit_avx2(src: &[u32], dst: &mut [u8]) {
        assert!(dst.len() >= src.len(), "dst slice shorter than src slice");
        let count = src.len();
        let src_ptr = src.as_ptr();
        let dst_ptr = dst.as_mut_ptr();
        let mut i = 0;

        // SAFETY: Bounds verified above: dst.len() >= count and src.len() == count.
        unsafe {
            let perm = _mm256_setr_epi32(0, 4, 1, 5, 2, 6, 3, 7);
            let mask8 = _mm256_set1_epi32(0xFF);
            while i + 32 <= count {
                let v0 =
                    _mm256_and_si256(_mm256_loadu_si256(src_ptr.add(i) as *const __m256i), mask8);
                let v1 = _mm256_and_si256(
                    _mm256_loadu_si256(src_ptr.add(i + 8) as *const __m256i),
                    mask8,
                );
                let v2 = _mm256_and_si256(
                    _mm256_loadu_si256(src_ptr.add(i + 16) as *const __m256i),
                    mask8,
                );
                let v3 = _mm256_and_si256(
                    _mm256_loadu_si256(src_ptr.add(i + 24) as *const __m256i),
                    mask8,
                );

                let p01 = _mm256_packus_epi32(v0, v1);
                let p23 = _mm256_packus_epi32(v2, v3);
                let packed = _mm256_packus_epi16(p01, p23);
                let ordered = _mm256_permutevar8x32_epi32(packed, perm);
                _mm256_storeu_si256(dst_ptr.add(i) as *mut __m256i, ordered);
                i += 32;
            }

            while i < count {
                *dst_ptr.add(i) = *src_ptr.add(i) as u8;
                i += 1;
            }
        }
    }

    /// AVX2-accelerated packing of 16-bit `u32` values into contiguous little-endian `u16` bytes.
    ///
    /// Processes 16 `u32` elements (64 bytes in -> 32 bytes out) per iteration.
    ///
    /// # Safety
    /// - Caller must ensure AVX2 target feature is supported on the host CPU.
    /// - Caller must guarantee `dst.len() >= src.len() * 2`.
    #[target_feature(enable = "avx2")]
    pub unsafe fn pack_16bit_avx2(src: &[u32], dst: &mut [u8]) {
        assert!(dst.len() >= src.len() * 2, "dst slice shorter than src * 2");
        let count = src.len();
        let src_ptr = src.as_ptr();
        let dst_ptr = dst.as_mut_ptr();
        let mut i = 0;

        // SAFETY: Bounds verified above: dst.len() >= count * 2 and src.len() == count.
        unsafe {
            let mask16 = _mm256_set1_epi32(0xFFFF);
            while i + 16 <= count {
                let v0 =
                    _mm256_and_si256(_mm256_loadu_si256(src_ptr.add(i) as *const __m256i), mask16);
                let v1 = _mm256_and_si256(
                    _mm256_loadu_si256(src_ptr.add(i + 8) as *const __m256i),
                    mask16,
                );

                let packed = _mm256_packus_epi32(v0, v1);
                let ordered = _mm256_permute4x64_epi64(packed, 0xD8);
                _mm256_storeu_si256(dst_ptr.add(i * 2) as *mut __m256i, ordered);
                i += 16;
            }

            while i < count {
                let le = (*src_ptr.add(i) as u16).to_le_bytes();
                *dst_ptr.add(i * 2) = le[0];
                *dst_ptr.add(i * 2 + 1) = le[1];
                i += 1;
            }
        }
    }

    /// AVX2-accelerated unpacking of 4-bit packed nibbles into `u32`.
    ///
    /// Processes 8 packed bytes -> 16 `u32` elements (64 bytes = 1 cache line) per iteration.
    ///
    /// # Safety
    /// - Caller must ensure AVX2 target feature is supported on the host CPU.
    /// - Caller must guarantee `src.len() >= dst.len().div_ceil(2)`.
    #[target_feature(enable = "avx2")]
    pub unsafe fn unpack_4bit_avx2(src: &[u8], dst: &mut [u32]) {
        assert!(
            src.len() >= dst.len().div_ceil(2),
            "src slice shorter than dst.div_ceil(2)"
        );
        let count = dst.len();
        let src_ptr = src.as_ptr();
        let dst_ptr = dst.as_mut_ptr();
        let mut i = 0;

        // SAFETY: Bounds verified above: src.len() >= count.div_ceil(2) and dst.len() == count.
        unsafe {
            let mask_lo = _mm_set1_epi8(0x0F);
            while i + 16 <= count {
                let b = _mm_loadl_epi64(src_ptr.add(i / 2) as *const __m128i);
                let lo = _mm_and_si128(b, mask_lo);
                let hi = _mm_and_si128(_mm_srli_epi16(b, 4), mask_lo);
                let interleaved = _mm_unpacklo_epi8(lo, hi);

                let v0 = _mm256_cvtepu8_epi32(interleaved);
                let v1 = _mm256_cvtepu8_epi32(_mm_srli_si128(interleaved, 8));

                _mm256_storeu_si256(dst_ptr.add(i) as *mut __m256i, v0);
                _mm256_storeu_si256(dst_ptr.add(i + 8) as *mut __m256i, v1);
                i += 16;
            }

            while i + 2 <= count {
                let byte = *src_ptr.add(i / 2);
                *dst_ptr.add(i) = (byte & 0x0F) as u32;
                *dst_ptr.add(i + 1) = ((byte >> 4) & 0x0F) as u32;
                i += 2;
            }

            if i < count {
                let byte = *src_ptr.add(i / 2);
                *dst_ptr.add(i) = (byte & 0x0F) as u32;
            }
        }
    }
}

#[cfg(target_arch = "aarch64")]
pub mod aarch64 {
    use core::arch::aarch64::*;

    /// NEON-accelerated packing of 8-bit `u32` values into `u8`.
    ///
    /// # Safety
    /// Caller must guarantee `dst.len() >= src.len()`.
    pub unsafe fn pack_8bit_neon(src: &[u32], dst: &mut [u8]) {
        assert!(dst.len() >= src.len(), "dst slice shorter than src slice");
        let count = src.len();
        let src_ptr = src.as_ptr();
        let dst_ptr = dst.as_mut_ptr();
        let mut i = 0;

        // SAFETY: Bounds verified above.
        unsafe {
            while i + 16 <= count {
                let v0 = vld1q_u32(src_ptr.add(i));
                let v1 = vld1q_u32(src_ptr.add(i + 4));
                let v2 = vld1q_u32(src_ptr.add(i + 8));
                let v3 = vld1q_u32(src_ptr.add(i + 12));

                let u16_0 = vcombine_u16(vmovn_u32(v0), vmovn_u32(v1));
                let u16_1 = vcombine_u16(vmovn_u32(v2), vmovn_u32(v3));
                let u8_all = vcombine_u8(vmovn_u16(u16_0), vmovn_u16(u16_1));
                vst1q_u8(dst_ptr.add(i), u8_all);
                i += 16;
            }

            while i < count {
                *dst_ptr.add(i) = *src_ptr.add(i) as u8;
                i += 1;
            }
        }
    }

    /// NEON-accelerated packing of 16-bit `u32` values into little-endian `u16` bytes.
    ///
    /// # Safety
    /// Caller must guarantee `dst.len() >= src.len() * 2`.
    pub unsafe fn pack_16bit_neon(src: &[u32], dst: &mut [u8]) {
        assert!(dst.len() >= src.len() * 2, "dst slice shorter than src * 2");
        let count = src.len();
        let src_ptr = src.as_ptr();
        let dst_ptr = dst.as_mut_ptr();
        let mut i = 0;

        // SAFETY: Bounds verified above.
        unsafe {
            while i + 8 <= count {
                let v0 = vld1q_u32(src_ptr.add(i));
                let v1 = vld1q_u32(src_ptr.add(i + 4));
                let u16_all = vcombine_u16(vmovn_u32(v0), vmovn_u32(v1));
                vst1q_u8(dst_ptr.add(i * 2), vreinterpretq_u8_u16(u16_all));
                i += 8;
            }

            while i < count {
                let le = (*src_ptr.add(i) as u16).to_le_bytes();
                *dst_ptr.add(i * 2) = le[0];
                *dst_ptr.add(i * 2 + 1) = le[1];
                i += 1;
            }
        }
    }

    /// NEON-accelerated unpacking of 4-bit packed nibbles into `u32`.
    ///
    /// # Safety
    /// Caller must guarantee `src.len() >= dst.len().div_ceil(2)`.
    pub unsafe fn unpack_4bit_neon(src: &[u8], dst: &mut [u32]) {
        assert!(
            src.len() >= dst.len().div_ceil(2),
            "src slice shorter than dst.div_ceil(2)"
        );
        let count = dst.len();
        let src_ptr = src.as_ptr();
        let dst_ptr = dst.as_mut_ptr();
        let mut i = 0;

        // SAFETY: Bounds verified above.
        unsafe {
            let mask = vdup_n_u8(0x0F);
            while i + 16 <= count {
                let b = vld1_u8(src_ptr.add(i / 2));
                let lo = vand_u8(b, mask);
                let hi = vshr_n_u8(b, 4);

                let z0 = vzip1_u8(lo, hi);
                let z1 = vzip2_u8(lo, hi);

                let lo16 = vmovl_u8(z0);
                let hi16 = vmovl_u8(z1);

                vst1q_u32(dst_ptr.add(i), vmovl_u16(vget_low_u16(lo16)));
                vst1q_u32(dst_ptr.add(i + 4), vmovl_u16(vget_high_u16(lo16)));
                vst1q_u32(dst_ptr.add(i + 8), vmovl_u16(vget_low_u16(hi16)));
                vst1q_u32(dst_ptr.add(i + 12), vmovl_u16(vget_high_u16(hi16)));
                i += 16;
            }

            while i + 2 <= count {
                let byte = *src_ptr.add(i / 2);
                *dst_ptr.add(i) = (byte & 0x0F) as u32;
                *dst_ptr.add(i + 1) = ((byte >> 4) & 0x0F) as u32;
                i += 2;
            }

            if i < count {
                let byte = *src_ptr.add(i / 2);
                *dst_ptr.add(i) = (byte & 0x0F) as u32;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    extern crate alloc;
    use alloc::vec;
    use alloc::vec::Vec;

    #[cfg(target_arch = "x86_64")]
    #[test]
    fn test_avx2_pack_and_unpack_4bit_parity() {
        if !super::has_avx2() {
            return;
        }
        for &len in &[0usize, 1, 2, 7, 8, 15, 16, 17, 31, 32, 33, 64, 257, 1024] {
            let src8: Vec<u32> = (0..len).map(|i| ((i * 37 + 13) & 0xFF) as u32).collect();
            let src16: Vec<u32> = (0..len).map(|i| ((i * 257 + 19) & 0xFFFF) as u32).collect();
            let packed4: Vec<u8> = (0..len.div_ceil(2))
                .map(|i| ((i * 53 + 7) & 0xFF) as u8)
                .collect();

            let expected8: Vec<u8> = src8.iter().map(|&v| v as u8).collect();
            let mut got8 = vec![0xAAu8; len];
            // SAFETY: AVX2 checked above and lengths match.
            unsafe { super::x86::pack_8bit_avx2(&src8, &mut got8) };
            assert_eq!(got8, expected8, "pack_8bit mismatch at len={len}");

            let mut expected16 = Vec::with_capacity(len * 2);
            for &v in &src16 {
                expected16.extend_from_slice(&(v as u16).to_le_bytes());
            }
            let mut got16 = vec![0xAAu8; len * 2];
            // SAFETY: AVX2 checked above and lengths match.
            unsafe { super::x86::pack_16bit_avx2(&src16, &mut got16) };
            assert_eq!(got16, expected16, "pack_16bit mismatch at len={len}");

            let mut expected4 = vec![0u32; len];
            for i in 0..len {
                let b = packed4[i / 2];
                expected4[i] = if i % 2 == 0 {
                    (b & 0x0F) as u32
                } else {
                    ((b >> 4) & 0x0F) as u32
                };
            }
            let mut got4 = vec![0xDEAD_BEEFu32; len];
            // SAFETY: AVX2 checked above and lengths match.
            unsafe { super::x86::unpack_4bit_avx2(&packed4, &mut got4) };
            assert_eq!(got4, expected4, "unpack_4bit mismatch at len={len}");
        }
    }
}
