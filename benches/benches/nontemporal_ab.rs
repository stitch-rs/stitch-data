use core::hint::black_box;
use criterion::{BenchmarkId, Criterion, Throughput, criterion_group, criterion_main};

#[cfg(target_arch = "x86_64")]
fn bench_unpack_8bit_ab(c: &mut Criterion) {
    if !stitch_data_transforms::simd::has_avx2() {
        return;
    }

    let mut group = c.benchmark_group("NonTemporal_AB/x86_64_unpack_8bit");
    let sizes: &[(usize, &str)] = &[
        (1024, "1K_4KB_L1"),
        (65_536, "64K_256KB_L2"),
        (1_048_576, "1M_4MB_L3"),
        (8_388_608, "8M_32MB_DRAM"),
    ];

    for &(n, label) in sizes {
        let src: Vec<u8> = (0..n).map(|i| (i & 0xFF) as u8).collect();
        let mut dst = vec![0u32; n];
        let out_bytes = (n * 4) as u64;
        group.throughput(Throughput::Bytes(out_bytes));

        group.bench_with_input(BenchmarkId::new("temporal_vmovdqu", label), &n, |b, _| {
            b.iter(|| unsafe {
                stitch_data_transforms::simd::x86::unpack_8bit_avx2(
                    black_box(&src),
                    black_box(&mut dst),
                );
                black_box(dst[0])
            });
        });

        group.bench_with_input(
            BenchmarkId::new("nontemporal_vmovntdq", label),
            &n,
            |b, _| {
                b.iter(|| unsafe {
                    stitch_data_transforms::simd::x86::unpack_8bit_avx2_nt(
                        black_box(&src),
                        black_box(&mut dst),
                    );
                    black_box(dst[0])
                });
            },
        );
    }

    group.finish();
}

#[cfg(target_arch = "x86_64")]
fn bench_unpack_16bit_ab(c: &mut Criterion) {
    if !stitch_data_transforms::simd::has_avx2() {
        return;
    }

    let mut group = c.benchmark_group("NonTemporal_AB/x86_64_unpack_16bit");
    let sizes: &[(usize, &str)] = &[
        (1024, "1K_4KB_L1"),
        (65_536, "64K_256KB_L2"),
        (1_048_576, "1M_4MB_L3"),
        (8_388_608, "8M_32MB_DRAM"),
    ];

    for &(n, label) in sizes {
        let src: Vec<u8> = (0..n * 2).map(|i| (i & 0xFF) as u8).collect();
        let mut dst = vec![0u32; n];
        let out_bytes = (n * 4) as u64;
        group.throughput(Throughput::Bytes(out_bytes));

        group.bench_with_input(BenchmarkId::new("temporal_vmovdqu", label), &n, |b, _| {
            b.iter(|| unsafe {
                stitch_data_transforms::simd::x86::unpack_16bit_avx2(
                    black_box(&src),
                    black_box(&mut dst),
                );
                black_box(dst[0])
            });
        });

        group.bench_with_input(
            BenchmarkId::new("nontemporal_vmovntdq", label),
            &n,
            |b, _| {
                b.iter(|| unsafe {
                    stitch_data_transforms::simd::x86::unpack_16bit_avx2_nt(
                        black_box(&src),
                        black_box(&mut dst),
                    );
                    black_box(dst[0])
                });
            },
        );
    }

    group.finish();
}

#[cfg(target_arch = "aarch64")]
fn bench_unpack_8bit_ab(c: &mut Criterion) {
    let mut group = c.benchmark_group("NonTemporal_AB/aarch64_unpack_8bit");
    let sizes: &[(usize, &str)] = &[
        (1024, "1K_4KB_L1"),
        (65_536, "64K_256KB_L2"),
        (1_048_576, "1M_4MB_L3"),
        (8_388_608, "8M_32MB_DRAM"),
    ];

    for &(n, label) in sizes {
        let src: Vec<u8> = (0..n).map(|i| (i & 0xFF) as u8).collect();
        let mut dst = vec![0u32; n];
        let out_bytes = (n * 4) as u64;
        group.throughput(Throughput::Bytes(out_bytes));

        group.bench_with_input(BenchmarkId::new("temporal_stp", label), &n, |b, _| {
            b.iter(|| unsafe {
                stitch_data_transforms::simd::aarch64::unpack_8bit_neon(
                    black_box(&src),
                    black_box(&mut dst),
                );
                black_box(dst[0])
            });
        });

        group.bench_with_input(BenchmarkId::new("nontemporal_stnp", label), &n, |b, _| {
            b.iter(|| unsafe {
                stitch_data_transforms::simd::aarch64::unpack_8bit_neon_nt(
                    black_box(&src),
                    black_box(&mut dst),
                );
                black_box(dst[0])
            });
        });
    }

    group.finish();
}

#[cfg(target_arch = "aarch64")]
fn bench_unpack_16bit_ab(c: &mut Criterion) {
    let mut group = c.benchmark_group("NonTemporal_AB/aarch64_unpack_16bit");
    let sizes: &[(usize, &str)] = &[
        (1024, "1K_4KB_L1"),
        (65_536, "64K_256KB_L2"),
        (1_048_576, "1M_4MB_L3"),
        (8_388_608, "8M_32MB_DRAM"),
    ];

    for &(n, label) in sizes {
        let src: Vec<u8> = (0..n * 2).map(|i| (i & 0xFF) as u8).collect();
        let mut dst = vec![0u32; n];
        let out_bytes = (n * 4) as u64;
        group.throughput(Throughput::Bytes(out_bytes));

        group.bench_with_input(BenchmarkId::new("temporal_stp", label), &n, |b, _| {
            b.iter(|| unsafe {
                stitch_data_transforms::simd::aarch64::unpack_16bit_neon(
                    black_box(&src),
                    black_box(&mut dst),
                );
                black_box(dst[0])
            });
        });

        group.bench_with_input(BenchmarkId::new("nontemporal_stnp", label), &n, |b, _| {
            b.iter(|| unsafe {
                stitch_data_transforms::simd::aarch64::unpack_16bit_neon_nt(
                    black_box(&src),
                    black_box(&mut dst),
                );
                black_box(dst[0])
            });
        });
    }

    group.finish();
}

criterion_group!(benches, bench_unpack_8bit_ab, bench_unpack_16bit_ab);
criterion_main!(benches);
