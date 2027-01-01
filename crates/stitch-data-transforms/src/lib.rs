//! Monomorphic transformation pipelines powered by `stitch-core`.

#![cfg_attr(not(feature = "std"), no_std)]

#[cfg(feature = "alloc")]
extern crate alloc;

pub mod bitpack;
pub mod byte_shuffle;
pub mod columnar;
pub mod container;
pub mod delta;
pub mod dict;
pub mod float;
pub mod pipeline;
pub mod rle;
pub mod simd;

pub use bitpack::BitPacker;
pub use byte_shuffle::{
    ByteShuffleError, byte_shuffle_4, byte_unshuffle_4, count_zero_high_bytes_shuffled,
};
pub use columnar::{
    ColumnCodecTag, ColumnSlice, ColumnSliceIndex, ColumnarBlockBuilder, ColumnarBlockReader,
    ColumnarBlockWriter, RecordBatchBuilder, decode_columnar_frame, decode_dict_column,
    decode_f32_column, decode_i32_column, decode_raw_column, decode_rle_column, decode_u32_column,
    encode_dict_column, encode_f32_column, encode_i32_column, encode_raw_column, encode_rle_column,
    encode_u32_column, read_bitpacked_u32_at,
};
pub use container::ContainerReader;
#[cfg(feature = "std")]
pub use container::ContainerWriter;
pub use delta::DeltaTransformer;
pub use dict::DictTransformer;
pub use float::GorillaCompressor;
pub use pipeline::{CompressionPipeline, DecompressionPipeline};
pub use rle::RleTransformer;
