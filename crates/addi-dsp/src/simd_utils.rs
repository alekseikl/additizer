//! Lane-wise walks over sample buffers.

use crate::{SIMD_LANES, Smp, WideSmp};

#[cfg(test)]
mod tests;

/// Map `samples` through `map` in groups of [`SIMD_LANES`] and write the results to `out`.
///
/// `samples` and `out` must have the same length. A trailing partial group is
/// zero-padded. Only the lanes that correspond to real input samples are stored.
#[inline(always)]
pub fn map(samples: &[Smp], out: &mut [Smp], mut map: impl FnMut(WideSmp) -> WideSmp) {
    assert!(samples.len() == out.len());

    let (in_chunks, in_rem) = samples.as_chunks::<SIMD_LANES>();
    let (out_chunks, out_rem) = out.as_chunks_mut::<SIMD_LANES>();

    for (out, input) in out_chunks.iter_mut().zip(in_chunks) {
        *out = map(WideSmp::new(*input)).to_array();
    }

    let n = in_rem.len();

    if n > 0 {
        let mut lanes = [0.0; SIMD_LANES];
        lanes[..n].copy_from_slice(&in_rem[..n]);
        let mapped = map(WideSmp::new(lanes)).to_array();
        out_rem[..n].copy_from_slice(&mapped[..n]);
    }
}

/// [`map`] over two buffers, passing each group to `map` as a pair of lanes.
///
/// `a`, `b`, and `out` must have the same length. A trailing partial group is
/// zero-padded. Only the lanes that correspond to real samples are stored.
#[inline(always)]
pub fn zip_map(
    a: &[Smp],
    b: &[Smp],
    out: &mut [Smp],
    mut map: impl FnMut(WideSmp, WideSmp) -> WideSmp,
) {
    assert!(a.len() == b.len() && a.len() == out.len());

    let (a_chunks, a_rem) = a.as_chunks::<SIMD_LANES>();
    let (b_chunks, b_rem) = b.as_chunks::<SIMD_LANES>();
    let (out_chunks, out_rem) = out.as_chunks_mut::<SIMD_LANES>();

    for ((out, a), b) in out_chunks.iter_mut().zip(a_chunks).zip(b_chunks) {
        *out = map(WideSmp::new(*a), WideSmp::new(*b)).to_array();
    }

    let n = a_rem.len();

    if n > 0 {
        let mut a_lanes = [0.0; SIMD_LANES];
        let mut b_lanes = [0.0; SIMD_LANES];
        a_lanes[..n].copy_from_slice(&a_rem[..n]);
        b_lanes[..n].copy_from_slice(&b_rem[..n]);
        let mapped = map(WideSmp::new(a_lanes), WideSmp::new(b_lanes)).to_array();
        out_rem[..n].copy_from_slice(&mapped[..n]);
    }
}

/// [`map`] over three buffers, passing each group to `map` as a triple of lanes.
///
/// `a`, `b`, `c`, and `out` must have the same length. A trailing partial group
/// is zero-padded. Only the lanes that correspond to real samples are stored.
#[inline(always)]
pub fn zip3_map(
    a: &[Smp],
    b: &[Smp],
    c: &[Smp],
    out: &mut [Smp],
    mut map: impl FnMut(WideSmp, WideSmp, WideSmp) -> WideSmp,
) {
    assert!(a.len() == b.len() && a.len() == c.len() && a.len() == out.len());

    let (a_chunks, a_rem) = a.as_chunks::<SIMD_LANES>();
    let (b_chunks, b_rem) = b.as_chunks::<SIMD_LANES>();
    let (c_chunks, c_rem) = c.as_chunks::<SIMD_LANES>();
    let (out_chunks, out_rem) = out.as_chunks_mut::<SIMD_LANES>();

    for (((out, a), b), c) in out_chunks
        .iter_mut()
        .zip(a_chunks)
        .zip(b_chunks)
        .zip(c_chunks)
    {
        *out = map(WideSmp::new(*a), WideSmp::new(*b), WideSmp::new(*c)).to_array();
    }

    let n = a_rem.len();

    if n > 0 {
        let mut a_lanes = [0.0; SIMD_LANES];
        let mut b_lanes = [0.0; SIMD_LANES];
        let mut c_lanes = [0.0; SIMD_LANES];
        a_lanes[..n].copy_from_slice(a_rem);
        b_lanes[..n].copy_from_slice(b_rem);
        c_lanes[..n].copy_from_slice(c_rem);
        let mapped = map(
            WideSmp::new(a_lanes),
            WideSmp::new(b_lanes),
            WideSmp::new(c_lanes),
        )
        .to_array();
        out_rem[..n].copy_from_slice(&mapped[..n]);
    }
}

/// Fill `out` with successive groups of [`SIMD_LANES`] from `fill`.
///
/// `fill` is called once per group. A trailing partial group is produced as
/// [`SIMD_LANES`] lanes; only the lanes that fit in `out` are stored.
#[inline(always)]
pub fn fill(out: &mut [Smp], mut fill: impl FnMut() -> WideSmp) {
    let (chunks, rem) = out.as_chunks_mut::<SIMD_LANES>();

    for chunk in chunks {
        *chunk = fill().to_array();
    }

    let n = rem.len();

    if n > 0 {
        let filled = fill().to_array();
        rem.copy_from_slice(&filled[..n]);
    }
}

/// [`map`] over one buffer, writing each group back in place.
#[inline(always)]
pub fn map_in_place(samples: &mut [Smp], mut map: impl FnMut(WideSmp) -> WideSmp) {
    let (chunks, rem) = samples.as_chunks_mut::<SIMD_LANES>();

    for chunk in chunks {
        *chunk = map(WideSmp::new(*chunk)).to_array();
    }

    let n = rem.len();

    if n > 0 {
        let mut lanes = [0.0; SIMD_LANES];
        lanes[..n].copy_from_slice(rem);
        let mapped = map(WideSmp::new(lanes)).to_array();
        rem.copy_from_slice(&mapped[..n]);
    }
}

/// Borrow every lane as its full sample slice.
///
/// [`load_lanes`] indexes the result one sample at a time.
#[inline(always)]
pub fn lane_refs<T: AsRef<[Smp]>>(lanes: &[T; SIMD_LANES]) -> [&[Smp]; SIMD_LANES] {
    lanes.each_ref().map(AsRef::as_ref)
}

/// Read one sample from each lane at `index`.
///
/// Every lane must have the same length, and that length must be greater than
/// `index`. This is the read side of [`store_lanes`].
#[inline(always)]
pub fn load_lanes(lanes: [&[Smp]; SIMD_LANES], index: usize) -> WideSmp {
    let len = lanes[0].len();
    // These hold after the caller slices every lane to the same length, so
    // they compile away. They are the fact that drops the per-sample bounds
    // check on the load below; without them that check comes back in the loop.
    assert!(index < len);

    let mut values = [0.0; SIMD_LANES];

    for lane in 0..SIMD_LANES {
        assert_eq!(lanes[lane].len(), len);
        values[lane] = lanes[lane][index];
    }

    WideSmp::new(values)
}

/// Write one sample of `values` into each lane at `index`.
///
/// Every lane must have the same length, and that length must be greater than
/// `index`. `N` follows the lane array, so it is not tied to four lanes.
#[inline(always)]
pub fn store_lanes<const N: usize>(lanes: &mut [&mut [Smp]; N], index: usize, values: [Smp; N]) {
    if N == 0 {
        return;
    }

    // These hold after the caller slices every lane to the same length, so
    // they compile away. They are the fact that drops the per-sample bounds
    // check on the store below; without them that check comes back in the loop.
    let len = lanes[0].len();
    assert!(index < len);

    for lane in 0..N {
        assert_eq!(lanes[lane].len(), len);
        lanes[lane][index] = values[lane];
    }
}

/// [`zip_map`] writing each group back into `a`.
///
/// `a` and `b` must have the same length. A trailing partial group is
/// zero-padded. Only the lanes that correspond to real samples are stored.
#[inline(always)]
pub fn zip_map_in_place(
    a: &mut [Smp],
    b: &[Smp],
    mut map: impl FnMut(WideSmp, WideSmp) -> WideSmp,
) {
    assert!(a.len() == b.len());

    let (a_chunks, a_rem) = a.as_chunks_mut::<SIMD_LANES>();
    let (b_chunks, b_rem) = b.as_chunks::<SIMD_LANES>();

    for (a, b) in a_chunks.iter_mut().zip(b_chunks) {
        *a = map(WideSmp::new(*a), WideSmp::new(*b)).to_array();
    }

    let n = a_rem.len();

    if n > 0 {
        let mut a_lanes = [0.0; SIMD_LANES];
        let mut b_lanes = [0.0; SIMD_LANES];
        a_lanes[..n].copy_from_slice(a_rem);
        b_lanes[..n].copy_from_slice(&b_rem[..n]);
        let mapped = map(WideSmp::new(a_lanes), WideSmp::new(b_lanes)).to_array();
        a_rem.copy_from_slice(&mapped[..n]);
    }
}
