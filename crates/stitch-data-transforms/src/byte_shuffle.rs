//! SIMD-accelerated 4-byte Byte-Plane Shuffle / Unshuffle (`f32` / `u32` / `i32`).
//!
//! Transposes an Array-of-Structures byte stream `[a0,a1,a2,a3, b0,b1,b2,b3, ...]` into
//! 4 contiguous byte planes `[plane0 | plane1 | plane2 | plane3]`.
//!
//! Separating exponent/high bytes into dedicated contiguous planes dramatically improves
//! downstream RLE / entropy compression on smooth telemetry & floating-point streams and
//! enables cache-efficient single-plane predicate scans (reading only 25% of cache lines).

use core::fmt;

/// Errors returned by byte-shuffle transforms when input/output slices violate invariants.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ByteShuffleError {
    /// Input byte length is not a multiple of the element width (4 bytes).
    UnalignedLength { len: usize },
    /// Destination buffer length does not match source length.
    LengthMismatch { src_len: usize, dst_len: usize },
}

impl fmt::Display for ByteShuffleError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match *self {
            Self::UnalignedLength { len } => {
                write!(
                    f,
                    "byte_shuffle_4 input length {len} is not a multiple of 4"
                )
            }
            Self::LengthMismatch { src_len, dst_len } => {
                write!(
                    f,
                    "byte_shuffle_4 buffer length mismatch: src={src_len}, dst={dst_len}"
                )
            }
        }
    }
}

impl core::error::Error for ByteShuffleError {}

/// Shuffles 4-byte elements in `src` into 4 contiguous byte planes in `dst`.
///
/// Layout of `dst` for `n = src.len() / 4` elements:
/// - `dst[0..n]`       = byte 0 of every element
/// - `dst[n..2*n]`     = byte 1 of every element
/// - `dst[2*n..3*n]`   = byte 2 of every element
/// - `dst[3*n..4*n]`   = byte 3 (MSB in little-endian) of every element
pub fn byte_shuffle_4(src: &[u8], dst: &mut [u8]) -> Result<(), ByteShuffleError> {
    if !src.len().is_multiple_of(4) {
        return Err(ByteShuffleError::UnalignedLength { len: src.len() });
    }
    if src.len() != dst.len() {
        return Err(ByteShuffleError::LengthMismatch {
            src_len: src.len(),
            dst_len: dst.len(),
        });
    }
    let n = src.len() / 4;
    if n == 0 {
        return Ok(());
    }

    #[cfg(all(target_arch = "x86_64", feature = "std"))]
    {
        if std::arch::is_x86_feature_detected!("avx2") {
            // SAFETY: AVX2 support verified via runtime feature detection; `src.len() == dst.len() == n * 4`.
            unsafe {
                byte_shuffle_4_avx2(src, dst, n);
            }
            return Ok(());
        }
    }

    #[cfg(target_arch = "aarch64")]
    {
        // SAFETY: NEON is mandatory on AArch64; `src.len() == dst.len() == n * 4`.
        unsafe {
            byte_shuffle_4_neon(src, dst, n);
        }
        return Ok(());
    }

    #[allow(unreachable_code)]
    {
        byte_shuffle_4_scalar(src, dst, n);
        Ok(())
    }
}

/// Unshuffles 4 contiguous byte planes in `src` back into interleaved 4-byte elements in `dst`.
pub fn byte_unshuffle_4(src: &[u8], dst: &mut [u8]) -> Result<(), ByteShuffleError> {
    if !src.len().is_multiple_of(4) {
        return Err(ByteShuffleError::UnalignedLength { len: src.len() });
    }
    if src.len() != dst.len() {
        return Err(ByteShuffleError::LengthMismatch {
            src_len: src.len(),
            dst_len: dst.len(),
        });
    }
    let n = src.len() / 4;
    if n == 0 {
        return Ok(());
    }

    #[cfg(all(target_arch = "x86_64", feature = "std"))]
    {
        if std::arch::is_x86_feature_detected!("avx2") {
            // SAFETY: AVX2 support verified via runtime feature detection; `src.len() == dst.len() == n * 4`.
            unsafe {
                byte_unshuffle_4_avx2(src, dst, n);
            }
            return Ok(());
        }
    }

    #[cfg(target_arch = "aarch64")]
    {
        // SAFETY: NEON is mandatory on AArch64; `src.len() == dst.len() == n * 4`.
        unsafe {
            byte_unshuffle_4_neon(src, dst, n);
        }
        return Ok(());
    }

    #[allow(unreachable_code)]
    {
        byte_unshuffle_4_scalar(src, dst, n);
        Ok(())
    }
}

/// Counts how many 4-byte little-endian elements have a `0x00` MSB (byte plane 3) by
/// scanning ONLY the contiguous 4th byte plane (25% of total memory bandwidth).
#[inline]
pub fn count_zero_high_bytes_shuffled(
    shuffled: &[u8],
    elem_count: usize,
) -> Result<usize, ByteShuffleError> {
    let expected = elem_count
        .checked_mul(4)
        .ok_or(ByteShuffleError::LengthMismatch {
            src_len: shuffled.len(),
            dst_len: usize::MAX,
        })?;
    if shuffled.len() != expected {
        return Err(ByteShuffleError::LengthMismatch {
            src_len: shuffled.len(),
            dst_len: expected,
        });
    }
    let plane3 = &shuffled[3 * elem_count..4 * elem_count];
    Ok(plane3.iter().filter(|&&b| b == 0).count())
}

#[inline]
fn byte_shuffle_4_scalar(src: &[u8], dst: &mut [u8], n: usize) {
    let (p0, rest) = dst.split_at_mut(n);
    let (p1, rest) = rest.split_at_mut(n);
    let (p2, p3) = rest.split_at_mut(n);
    for i in 0..n {
        let base = i * 4;
        p0[i] = src[base];
        p1[i] = src[base + 1];
        p2[i] = src[base + 2];
        p3[i] = src[base + 3];
    }
}

#[inline]
fn byte_unshuffle_4_scalar(src: &[u8], dst: &mut [u8], n: usize) {
    let p0 = &src[0..n];
    let p1 = &src[n..2 * n];
    let p2 = &src[2 * n..3 * n];
    let p3 = &src[3 * n..4 * n];
    for i in 0..n {
        let base = i * 4;
        dst[base] = p0[i];
        dst[base + 1] = p1[i];
        dst[base + 2] = p2[i];
        dst[base + 3] = p3[i];
    }
}

#[cfg(all(target_arch = "x86_64", feature = "std"))]
#[target_feature(enable = "avx2")]
unsafe fn byte_shuffle_4_avx2(src: &[u8], dst: &mut [u8], n: usize) {
    use core::arch::x86_64::*;

    // Group 4-byte lanes within each 128-bit half:
    // [a0,a1,a2,a3, b0,b1,b2,b3, c0,c1,c2,c3, d0,d1,d2,d3]
    // -> [a0,b0,c0,d0, a1,b1,c1,d1, a2,b2,c2,d2, a3,b3,c3,d3]
    let mask = _mm256_setr_epi8(
        0, 4, 8, 12, 1, 5, 9, 13, 2, 6, 10, 14, 3, 7, 11, 15, // low 128-bit lane
        0, 4, 8, 12, 1, 5, 9, 13, 2, 6, 10, 14, 3, 7, 11, 15, // high 128-bit lane
    );
    // Permute 32-bit dwords across lanes so low 128b holds [p0_lo, p0_hi, p1_lo, p1_hi]
    // and high 128b holds [p2_lo, p2_hi, p3_lo, p3_hi].
    let perm = _mm256_setr_epi32(0, 4, 1, 5, 2, 6, 3, 7);

    let chunks = n / 8;
    let src_ptr = src.as_ptr();
    let dst_ptr = dst.as_mut_ptr();

    for c in 0..chunks {
        let elem_off = c * 8;
        // SAFETY: `elem_off + 8 <= n`, so `elem_off * 4 + 32 <= src.len()` and each plane write is 8 bytes in bounds.
        unsafe {
            let v = _mm256_loadu_si256(src_ptr.add(elem_off * 4) as *const __m256i);
            let grouped = _mm256_shuffle_epi8(v, mask);
            let ordered = _mm256_permutevar8x32_epi32(grouped, perm);

            let lo = _mm256_castsi256_si128(ordered);
            let hi = _mm256_extracti128_si256(ordered, 1);

            let p0_val = _mm_cvtsi128_si64(lo) as u64;
            let p1_val = _mm_extract_epi64(lo, 1) as u64;
            let p2_val = _mm_cvtsi128_si64(hi) as u64;
            let p3_val = _mm_extract_epi64(hi, 1) as u64;

            (dst_ptr.add(elem_off) as *mut u64).write_unaligned(p0_val);
            (dst_ptr.add(n + elem_off) as *mut u64).write_unaligned(p1_val);
            (dst_ptr.add(2 * n + elem_off) as *mut u64).write_unaligned(p2_val);
            (dst_ptr.add(3 * n + elem_off) as *mut u64).write_unaligned(p3_val);
        }
    }

    for i in (chunks * 8)..n {
        let base = i * 4;
        dst[i] = src[base];
        dst[n + i] = src[base + 1];
        dst[2 * n + i] = src[base + 2];
        dst[3 * n + i] = src[base + 3];
    }
}

#[cfg(all(target_arch = "x86_64", feature = "std"))]
#[target_feature(enable = "avx2")]
unsafe fn byte_unshuffle_4_avx2(src: &[u8], dst: &mut [u8], n: usize) {
    use core::arch::x86_64::*;

    let chunks = n / 8;
    let src_ptr = src.as_ptr();
    let dst_ptr = dst.as_mut_ptr();

    for c in 0..chunks {
        let elem_off = c * 8;
        // SAFETY: `elem_off + 8 <= n`, so all 8-byte plane reads and the 32-byte dst store are in bounds.
        unsafe {
            let p0 = (src_ptr.add(elem_off) as *const u64).read_unaligned() as i64;
            let p1 = (src_ptr.add(n + elem_off) as *const u64).read_unaligned() as i64;
            let p2 = (src_ptr.add(2 * n + elem_off) as *const u64).read_unaligned() as i64;
            let p3 = (src_ptr.add(3 * n + elem_off) as *const u64).read_unaligned() as i64;

            let v0 = _mm_cvtsi64_si128(p0);
            let v1 = _mm_cvtsi64_si128(p1);
            let v2 = _mm_cvtsi64_si128(p2);
            let v3 = _mm_cvtsi64_si128(p3);

            let lo01 = _mm_unpacklo_epi8(v0, v1); // [a0,a1, b0,b1, ..., h0,h1]
            let lo23 = _mm_unpacklo_epi8(v2, v3); // [a2,a3, b2,b3, ..., h2,h3]

            let out_lo = _mm_unpacklo_epi16(lo01, lo23); // elems 0..4
            let out_hi = _mm_unpackhi_epi16(lo01, lo23); // elems 4..8

            _mm_storeu_si128(dst_ptr.add(elem_off * 4) as *mut __m128i, out_lo);
            _mm_storeu_si128(dst_ptr.add(elem_off * 4 + 16) as *mut __m128i, out_hi);
        }
    }

    for i in (chunks * 8)..n {
        let base = i * 4;
        dst[base] = src[i];
        dst[base + 1] = src[n + i];
        dst[base + 2] = src[2 * n + i];
        dst[base + 3] = src[3 * n + i];
    }
}

#[cfg(target_arch = "aarch64")]
unsafe fn byte_shuffle_4_neon(src: &[u8], dst: &mut [u8], n: usize) {
    use core::arch::aarch64::*;

    let chunks = n / 16;
    let src_ptr = src.as_ptr();
    let dst_ptr = dst.as_mut_ptr();

    for c in 0..chunks {
        let elem_off = c * 16;
        // SAFETY: `elem_off + 16 <= n`, so 64-byte load and four 16-byte plane stores are in bounds.
        unsafe {
            let planes = vld4q_u8(src_ptr.add(elem_off * 4));
            vst1q_u8(dst_ptr.add(elem_off), planes.0);
            vst1q_u8(dst_ptr.add(n + elem_off), planes.1);
            vst1q_u8(dst_ptr.add(2 * n + elem_off), planes.2);
            vst1q_u8(dst_ptr.add(3 * n + elem_off), planes.3);
        }
    }

    for i in (chunks * 16)..n {
        let base = i * 4;
        dst[i] = src[base];
        dst[n + i] = src[base + 1];
        dst[2 * n + i] = src[base + 2];
        dst[3 * n + i] = src[base + 3];
    }
}

#[cfg(target_arch = "aarch64")]
unsafe fn byte_unshuffle_4_neon(src: &[u8], dst: &mut [u8], n: usize) {
    use core::arch::aarch64::*;

    let chunks = n / 16;
    let src_ptr = src.as_ptr();
    let dst_ptr = dst.as_mut_ptr();

    for c in 0..chunks {
        let elem_off = c * 16;
        // SAFETY: `elem_off + 16 <= n`, so four 16-byte plane loads and 64-byte interleaved store are in bounds.
        unsafe {
            let p0 = vld1q_u8(src_ptr.add(elem_off));
            let p1 = vld1q_u8(src_ptr.add(n + elem_off));
            let p2 = vld1q_u8(src_ptr.add(2 * n + elem_off));
            let p3 = vld1q_u8(src_ptr.add(3 * n + elem_off));
            vst4q_u8(dst_ptr.add(elem_off * 4), uint8x16x4_t(p0, p1, p2, p3));
        }
    }

    for i in (chunks * 16)..n {
        let base = i * 4;
        dst[base] = src[i];
        dst[base + 1] = src[n + i];
        dst[base + 2] = src[2 * n + i];
        dst[base + 3] = src[3 * n + i];
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    #[test]
    fn test_byte_shuffle_roundtrip_and_zero_high_byte_scan() {
        let values: [u32; 19] = [
            0x0011_2233,
            0x0144_5566,
            0x0077_8899,
            0xFFAA_BBCC,
            0x0000_0001,
            0x0000_0002,
            0x0000_0003,
            0x8000_0004,
            0x0012_3456,
            0x0023_4567,
            0x0034_5678,
            0x0045_6789,
            0x7F00_0000,
            0x0000_FFFF,
            0x00FF_00FF,
            0x0000_0000,
            0x0102_0304,
            0x0000_1234,
            0xDEAD_BEEF,
        ];
        let mut src = Vec::with_capacity(values.len() * 4);
        for v in values {
            src.extend_from_slice(&v.to_le_bytes());
        }
        let mut shuffled = vec![0u8; src.len()];
        let mut restored = vec![0u8; src.len()];
        let mut scalar_ref = vec![0u8; src.len()];

        byte_shuffle_4(&src, &mut shuffled).unwrap();
        byte_shuffle_4_scalar(&src, &mut scalar_ref, values.len());
        assert_eq!(shuffled, scalar_ref, "SIMD must match scalar bit-for-bit");

        byte_unshuffle_4(&shuffled, &mut restored).unwrap();
        assert_eq!(restored, src);

        let expected_zero_msb = values.iter().filter(|&&v| (v >> 24) == 0).count();
        assert_eq!(
            count_zero_high_bytes_shuffled(&shuffled, values.len()).unwrap(),
            expected_zero_msb
        );
    }

    #[test]
    fn test_byte_shuffle_rejects_bad_lengths() {
        let mut dst = [0u8; 8];
        assert_eq!(
            byte_shuffle_4(&[1, 2, 3], &mut dst),
            Err(ByteShuffleError::UnalignedLength { len: 3 })
        );
        assert_eq!(
            byte_shuffle_4(&[1, 2, 3, 4], &mut dst),
            Err(ByteShuffleError::LengthMismatch {
                src_len: 4,
                dst_len: 8
            })
        );
    }

    proptest! {
        #[test]
        fn proptest_byte_shuffle_4_arbitrary_lengths(elems in prop::collection::vec(any::<u32>(), 0..512)) {
            let mut src = Vec::with_capacity(elems.len() * 4);
            for v in &elems {
                src.extend_from_slice(&v.to_le_bytes());
            }
            let mut shuffled = vec![0u8; src.len()];
            let mut scalar_ref = vec![0u8; src.len()];
            let mut unshuffled = vec![0u8; src.len()];

            byte_shuffle_4(&src, &mut shuffled).unwrap();
            byte_shuffle_4_scalar(&src, &mut scalar_ref, elems.len());
            prop_assert_eq!(&shuffled, &scalar_ref);

            byte_unshuffle_4(&shuffled, &mut unshuffled).unwrap();
            prop_assert_eq!(&unshuffled, &src);
        }
    }
}
