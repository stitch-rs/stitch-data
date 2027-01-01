<!-- markdownlint-disable MD024 -->
# Changelog

All notable changes to this project will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

## [0.4.0] - 2026-12-31

### Added

- **SIMD 4-Byte Plane Shuffle (`stitch-data-transforms::byte_shuffle`)**: added `#![no_std]`-compatible `byte_shuffle_4`, `byte_unshuffle_4`, and `count_zero_high_bytes_shuffled` with runtime-dispatched AVX2 (`_mm256_shuffle_epi8`) and AArch64 NEON (`vld4q_u8`/`vst4q_u8`) kernels plus scalar fallback.
  - Criterion A/B (`structural_encoding_ab.rs`, 4,096 realistic physics telemetry ticks, 16 KiB):
    - `byte_shuffle_4_simd`: **`482.3 ns`** (**`31.64 GiB/s`**)
    - `byte_unshuffle_4_simd`: **`342.4 ns`** (**`44.56 GiB/s`**)
    - RLE payload size: `30,508 B` → **`24,596 B`** (**−19.4%**)
    - MSB zero-byte scan: AoS strided `1.341 µs` (`11.38 GiB/s`) → shuffled plane-3 **`1.178 µs`** (`12.96 GiB/s`, **1.14× faster**, reading 25% of cache lines).
- **`pack-kit` telemetry integration (`stitch-data-transforms`)**: integrated `pack-kit` (`#[derive(Pack)]`, `odd-int` `U24` carrier) for compact bounded telemetry status records: `24,576 B` (`6 B/rec`) → **`12,288 B`** (`3 B/rec`, **−50.0%**) at **`4.19 Gelem/s`** single-field read.
- Bumped workspace version from `0.3.0` to `0.4.0`.

## [0.3.0] - 2026-12-30

### Changed

- **Ecosystem consolidation (`stitch-data-core`)**: integrated `silicon-kit` (`CpuCaps`) to replace raw ARM64 `is_aarch64_feature_detected!("crc")` dispatch in `crc.rs`, and declared `align-kit` in the workspace for shared cache-line primitives.
- Bumped workspace version from `0.2.0` to `0.3.0`.

## [0.2.0] - 2026-12-29

### Performance

- **SIMD `BitPacker` (`stitch-data-transforms`)**: added AVX2/NEON `pack_u32` (8-bit, 16-bit) and `unpack_u32` (4-bit), removed redundant `body.fill(0)` for `{4, 8, 12, 16, 32}` bit widths.
  - Criterion A/B: `unpack_4b +111.4% (2.10x)`, `pack_16b +85.1% (1.85x)`, `unpack_32b +67.7% (1.65x)`, `pack_8b +16.6%`, `pack_32b +9.2%`, `pack_4b +4.9%`, `pack_12b +4.2%`.
- **RLE decoder (`stitch-data-transforms`)**: hoisted bounds check and replaced manual loop with `.fill(val)` in `decode_u32_ext` (`run_16 +56.6%`, `run_256 +13.7%`).
- **Dictionary encoding (`stitch-data-transforms`)**: replaced linear scan with O(1) 1 KiB stack hash table in `DictTransformer::encode_u32`.
- **CRC32C & feature detection (`stitch-data-core`)**: added runtime ARM64 `is_aarch64_feature_detected!("crc")` dispatch and compile-time `#[cfg(target_feature = "avx2")]` fold in `has_avx2()`.
- **Version bump**: bumped workspace crates to `0.2.0`.

### Added

- **True Columnar (SoA) Block Compression & In-Memory Transposition (v0.3.0)**:
  - Implemented `ColumnarBlockWriter` and `ColumnarBlockReader` for
    self-describing Structure-of-Arrays (SoA) containers with zero heap allocations.
  - Added specialized column encoding and decoding routines for
    `u32`/`u16`/`u8` (`AdaptiveU32`), `i32`/`i16`/`i8` (`DeltaZigZagI32`),
    and `f32` (`GorillaF32`).
  - Extended `#[derive(Record)]` to automatically synthesize chunked
    columnar transposition loops (processing in 256-element L1D cache blocks).
  - Upgraded `RecordBatchBuilder::flush` to dispatch to columnar compression
    when `OptimizationProfile::MaxDensity` is selected, and added
    `flush_columnar` and `decode_columnar_frame`.
  - Proved nearly 2x size reduction (264 bytes vs 513 bytes) on correlated
    sensor telemetry batches with 100% exact fidelity and 0 undefined behavior
    under Miri.

- **Specification, CI Gates & Production Examples (Category 6)**:
  - Formally upgraded wire specification to **RFC Wire Format Specification v1.1**
    in `docs/RFC_WIRE_FORMAT_V1.md` detailing Gorilla Float bitstream bounds,
    signed wrapping deltas, bounded bit-packing, zero-copy vectored framing,
    stream resynchronization, and FNV-1a 64-bit schema fingerprinting.
  - Production reference example: Real-time UDP Multiplayer Game Telemetry
    (`examples/udp_game_telemetry.rs`) simulating 64 players at 128Hz with
    `RecordBatchBuilder`, vectored framing, and stream noise recovery.
  - Production reference example: Constrained Embedded IoT / Sensor Node
    (`examples/embedded_sensor_node.rs`) demonstrating stack-only 128-byte
    encoding with zero heap allocations and schema integrity validation.
  - CI regression gates in `.github/workflows/ci.yml` running adversarial
    fuzzing (100k iterations), benchmark smoke checks, and example verification.
- **Adversarial Fuzzing, Miri UB Audit & Security Hardening (Category 5)**:
  - Adversarial fuzzing crate `crates/cbp-fuzz` and `fuzz/` libFuzzer targets
    for `unpack_frame`, `decode_prefix_varint`, `BitPacker`, `GorillaCompressor`,
    and `StreamResyncParser`.
  - Deterministic 100,000-iteration adversarial test suite covering payload
    truncation attacks across all byte boundaries, single-bit and burst CRC
    corruption rejection, DoS payload size defense ($2^{30}$ bytes), schema
    spoofing, and stream noise recovery.
  - Undefined behavior & memory safety audit with Miri (`cargo +nightly miri`):
    100% of unit and integration tests verified clean across `cbp-core`,
    `cbp-transforms`, and `cbp`, proving zero pointer aliasing violations,
    strict alignment compliance, and sound `MaybeUninit` usage.
  - Dependency vulnerability scan via `cargo audit`: 0 security CVEs found.
- **Developer Experience, Codec Layer & Macros (Category 4)**:
  - Procedural derive macro `#[derive(CbpRecord)]` in new workspace member
    `crates/cbp-derive`.
  - Field routing attributes (`#[cbp(varint)]`, `#[cbp(zigzag)]`,
    `#[cbp(raw)]`, `#[cbp(bits = N)]`, `#[cbp(codec = ...)]`) with sub-byte
    bitstream packing and dual-profile dispatch (-O0 Direct vs -O2 Balanced).
  - Compile-time 64-bit schema fingerprinting (`SCHEMA_HASH: u64`) using FNV-1a
    with fail-fast validation (`CbpError::SchemaMismatch`).
  - Cache-conscious `RecordBatchBuilder<T: CbpRecord, const CAPACITY: usize>`
    (aliased as `ColumnarBlockBuilder`) in `crates/cbp-transforms/src/columnar.rs`
    providing inline stack batching with $O(1)$ push and zero-allocation flushing.
  - Benchmarked performance: single-record encode in **8.71 ns** (**2.57 GiB/s**,
    2.19x faster than Protobuf prost and 4.92x faster than Bincode); batch 64
    snapshots in **726.69 ns** (2.08x faster than Protobuf prost) with
    **31.1% smaller wire size** and 0 heap allocations.
- **Zero-Copy, Vectored I/O & Streaming Transport (Category 3)**:
  - Incremental and multi-slice Castagnoli CRC32 (`crc32_castagnoli_update`,
    `crc32_castagnoli_slices`) across non-contiguous memory slices.
  - Scatter-gather vectored framing (`pack_frame_vectored`) with stack header,
    borrowed payload, and stack CRC footer (`VectoredFrame`), eliminating payload
    copies and providing `.io_slices()` for direct `writev` system calls.
    Accelerates 1 KiB framing by **1.82x** and saves 38.2 µs per megabyte.
  - Zero-copy cursor-based `FrameReader` and `FrameView` yielding frames from
    multi-frame stream buffers at **12.76 GiB/s** (19.34 ns/frame).
  - High-throughput stream boundary detection (`find_magic`) using AVX2 SIMD
    vector scanning at **35.41 GiB/s** (3.38x faster than SWAR).
  - Resilient stream recovery parser (`resync_frame`, `StreamResyncParser`)
    recovering valid frame boundaries from noisy or corrupted streams in
    **27.14 ns**.
- **Hardware Optimizations & SIMD Acceleration (Category 2)**:
  - Runtime AVX2 CPU feature detection (`has_avx2()`) via `__cpuid_count(7, 0)`
    and `_xgetbv(0)` for `#![no_std]`.
  - In-place vector Delta encoding (`delta_encode_u32` / `delta_encode_i32`) via
    register shifts (`_mm_slli_si128` + `_mm_sub_epi32`), achieving **36.49 GiB/s**.
  - Vectorized prefix-sum Delta decoding (`delta_decode_u32` / `delta_decode_i32`)
    using parallel Kogge-Stone scan cascade, achieving **13.27 GiB/s**.
  - High-performance SIMD & SWAR `BitPacker`:
    - 8-bit AVX2 zero-extension unpacking: **83.94 GiB/s** (53.2x speedup).
    - 16-bit AVX2 zero-extension unpacking: **69.80 GiB/s** (93.1x speedup).
    - 32-bit zero-copy word unpacking: **102.09 GiB/s** (25.0x speedup).
    - 12-bit pairwise 24-bit pack/unpack: **6.88 GiB/s** (8.8x speedup).
    - 4-bit dual-nibble pack/unpack: **26.80 GiB/s** unpack (16.5x speedup).
    - 1-bit bitmap pack/unpack: **6.24 GiB/s** unpack (3.8x speedup).
    - 64-bit SWAR accumulator bitstream reader/writer for $W \in [1, 32]$.
- **Adaptive Optimization Profiles & Transforms (Category 1)**:
  - Dynamic behavioral profile dispatch in monomorphic pipelines:
    - `-O0 Direct`: Zero-overhead memory bus saturation (**55.6 GiB/s**).
    - `-O1 Realtime`: Aligned sub-microsecond game tick codec (**14.0 GiB/s**).
    - `-O2 Balanced`: Monomorphic Delta + BitPack pipeline (**3.58 GiB/s**).
    - `-O3 MaxDensity`: Dynamic entropy competition (**1.84 GiB/s**).
  - Lossless Floating-Point Compression (`GorillaCompressor` in `float.rs`):
    - IEEE-754 XOR delta encoding achieving **58.2% wire saving on f32** and
      **64.7% wire saving on f64** with bit-exact preservation.
  - Signed Integer Delta Pipeline:
    - In-place wrapping deltas for `i32` (`delta_encode_i32`, `delta_decode_i32`)
      with two's complement safety.
- **Hardware-Accelerated Castagnoli CRC32 (P0 Milestone)**:
  - Architecture-specific hardware acceleration: Intel x86_64 SSE4.2
    (`_mm_crc32_u64` unroll x4) and ARMv8 CRC (`__crc32cd`).
  - Compile-time slicing-by-8 fallback table (8 KiB in `.rodata`) for `#![no_std]`.
  - Achieved **11.00 GiB/s** CRC32 throughput (46.1x speedup) and **6.76 µs**
    `pack_frame` at 64 KiB (38.8x speedup).
- Multi-target Criterion microbenchmark harness (`benches/benches/*.rs`).
- Deterministic size and roundtrip verification harness (`benches/src/main.rs`)
  with global `CountingAllocator` verifying zero heap allocations on hot paths.
- Deterministic Lehmer LCG workload datasets and bench-only reference containers
  in `benches/src/scenarios.rs`.
- Comprehensive empirical performance analysis report and claims audit in
  `docs/BENCHMARKS.md` (IPAtlas rigor level).
- Smoke benchmark and invariant check step in `.github/workflows/ci.yml`.

### Fixed

- **Gorilla Float Bitstream Bounds Validation**: Fixed integer underflow and
  left-shift overflow in `GorillaCompressor::decompress_f32` and `decompress_f64`
  by rejecting malformed bitstreams with `leading + len > 32` or
  `leading + len > 64` with `CbpError::PayloadDecodeError` (discovered via
  adversarial fuzzer).
- **Issue CBP-01**: Fixed off-by-one return in `BitPacker::unpack_u32` by
  implementing `BitReader::bytes_read()`, ensuring exact bitstream alignment.

## [0.1.0] - 2025-10-04

### Added

- Initial project structure (legacy prototype).
