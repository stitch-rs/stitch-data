use std::hint::black_box;

use criterion::{Criterion, Throughput, criterion_group, criterion_main};
use pack_kit::{Bounded, Pack, Packable};
use stitch_data_transforms::{byte_shuffle_4, byte_unshuffle_4, count_zero_high_bytes_shuffled};

#[derive(Pack, Debug, Clone, Copy, PartialEq, Eq)]
#[pack(auto)]
struct TelemetryFlagsPacked {
    channel: Bounded<4>,
    quality: Bounded<4>,
    sensor_mode: Bounded<12>,
    battery_band: Bounded<8>,
    temp_bucket: Bounded<101>,
    error_code: Bounded<64>,
}

#[repr(C)]
#[derive(Debug, Clone, Copy)]
struct TelemetryFlagsFlat {
    channel: u8,
    quality: u8,
    sensor_mode: u8,
    battery_band: u8,
    temp_bucket: u8,
    error_code: u8,
}

/// Simple byte-level RLE size estimator to measure structural entropy reduction after ByteShuffle4.
fn rle_compressed_size(bytes: &[u8]) -> usize {
    if bytes.is_empty() {
        return 0;
    }
    let mut out = 0usize;
    let mut i = 0;
    while i < bytes.len() {
        let b = bytes[i];
        let mut run = 1usize;
        while i + run < bytes.len() && bytes[i + run] == b && run < 255 {
            run += 1;
        }
        out += 2; // (run_len, byte)
        i += run;
    }
    out
}

fn generate_realistic_physics_telemetry(ticks: usize) -> Vec<u8> {
    let mut raw = Vec::with_capacity(ticks * 4);
    let mut pos: f32 = 128.0;
    let mut vel: f32 = 0.75;
    for t in 0..ticks {
        let accel = ((t as f32) * 0.03125).sin() * 0.15;
        vel = (vel + accel).clamp(-4.0, 4.0);
        pos += vel * 0.016;
        // Mix ~25% quiet/small integer-like ticks with smooth f32 trajectories
        let word = if t % 4 == 0 {
            (t as u32) & 0x0003_FFFF // MSB == 0x00
        } else {
            pos.to_bits()
        };
        raw.extend_from_slice(&word.to_le_bytes());
    }
    raw
}

fn bench_byte_shuffle_and_pack_kit(c: &mut Criterion) {
    const TICKS: usize = 4_096;
    let raw = generate_realistic_physics_telemetry(TICKS);
    let mut shuffled = vec![0u8; raw.len()];
    let mut restored = vec![0u8; raw.len()];

    byte_shuffle_4(&raw, &mut shuffled).unwrap();
    byte_unshuffle_4(&shuffled, &mut restored).unwrap();
    assert_eq!(restored, raw, "ByteShuffle4 roundtrip parity failed");

    let raw_rle = rle_compressed_size(&raw);
    let shuf_rle = rle_compressed_size(&shuffled);
    eprintln!(
        "\n[stitch-data ByteShuffle4] 4096 ticks ({} B): raw RLE={} B -> shuffled RLE={} B ({:.1}% reduction)",
        raw.len(),
        raw_rle,
        shuf_rle,
        (1.0 - (shuf_rle as f64 / raw_rle as f64)) * 100.0
    );

    let aos_zero_msb = raw.as_chunks::<4>().0.iter().filter(|c| c[3] == 0).count();
    let plane_zero_msb = count_zero_high_bytes_shuffled(&shuffled, TICKS).unwrap();
    assert_eq!(aos_zero_msb, plane_zero_msb);

    let mut group = c.benchmark_group("stitch_byte_shuffle_4096");
    group.throughput(Throughput::Bytes(raw.len() as u64));

    group.bench_function("byte_shuffle_4_simd", |b| {
        b.iter(|| {
            byte_shuffle_4(black_box(&raw), black_box(&mut shuffled)).unwrap();
        })
    });

    group.bench_function("byte_unshuffle_4_simd", |b| {
        b.iter(|| {
            byte_unshuffle_4(black_box(&shuffled), black_box(&mut restored)).unwrap();
        })
    });

    group.bench_function("msb_zero_scan_aos_strided", |b| {
        b.iter(|| {
            let cnt = black_box(&raw)
                .as_chunks::<4>()
                .0
                .iter()
                .filter(|c| c[3] == 0)
                .count();
            black_box(cnt)
        })
    });

    group.bench_function("msb_zero_scan_shuffled_plane3", |b| {
        b.iter(|| {
            let cnt = count_zero_high_bytes_shuffled(black_box(&shuffled), TICKS).unwrap();
            black_box(cnt)
        })
    });
    group.finish();

    // A/B 2: pack-kit telemetry metadata (U24 3B vs repr(C) 6B)
    let mut flat_flags = Vec::with_capacity(TICKS);
    let mut packed_flags = Vec::with_capacity(TICKS);
    for t in 0..TICKS {
        let f = TelemetryFlagsFlat {
            channel: (t % 4) as u8,
            quality: ((t * 3) % 4) as u8,
            sensor_mode: ((t * 5) % 12) as u8,
            battery_band: ((t * 7) % 8) as u8,
            temp_bucket: ((t * 11) % 101) as u8,
            error_code: ((t * 13) % 64) as u8,
        };
        let p = TelemetryFlagsPacked {
            channel: Bounded::new(f.channel as u64).unwrap(),
            quality: Bounded::new(f.quality as u64).unwrap(),
            sensor_mode: Bounded::new(f.sensor_mode as u64).unwrap(),
            battery_band: Bounded::new(f.battery_band as u64).unwrap(),
            temp_bucket: Bounded::new(f.temp_bucket as u64).unwrap(),
            error_code: Bounded::new(f.error_code as u64).unwrap(),
        }
        .pack();
        flat_flags.push(f);
        packed_flags.push(p);
    }

    eprintln!(
        "[stitch-data pack-kit] 4096 telemetry records: flat={} B ({} B/rec) vs pack-kit={} B ({} B/rec)",
        flat_flags.len() * core::mem::size_of::<TelemetryFlagsFlat>(),
        core::mem::size_of::<TelemetryFlagsFlat>(),
        packed_flags.len() * core::mem::size_of_val(&packed_flags[0]),
        core::mem::size_of_val(&packed_flags[0])
    );

    let mut pgroup = c.benchmark_group("stitch_telemetry_pack_4096");
    pgroup.throughput(Throughput::Elements(TICKS as u64));
    pgroup.bench_function("flat_repr_c_temp_sum", |b| {
        b.iter(|| {
            let mut sum = 0u64;
            for f in black_box(&flat_flags) {
                sum += f.temp_bucket as u64;
            }
            black_box(sum)
        })
    });
    pgroup.bench_function("pack_kit_u24_temp_sum", |b| {
        b.iter(|| {
            let mut sum = 0u64;
            for p in black_box(&packed_flags) {
                sum += p.temp_bucket().get();
            }
            black_box(sum)
        })
    });
    pgroup.finish();
}

criterion_group!(benches, bench_byte_shuffle_and_pack_kit);
criterion_main!(benches);
