use crate::{SIMD_LANES, WideSmp};

fn successive(start: f32) -> WideSmp {
    WideSmp::new(std::array::from_fn(|lane| start + lane as f32))
}

use super::{
    fill, lane_refs, load_lanes, map, map_in_place, store_lanes, zip_map, zip_map_in_place,
    zip3_map,
};

#[test]
fn map_chunks_and_zeroes_remainder() {
    let mut out = [0.0; 5];
    map(&[1.0, 2.0, 3.0, 4.0, 5.0], &mut out, |lanes| {
        lanes + WideSmp::splat(10.0)
    });
    assert_eq!(out, [11.0, 12.0, 13.0, 14.0, 15.0]);

    let mut out = [0.0; 2];
    map(&[1.0, 2.0], &mut out, |lanes| {
        WideSmp::splat(lanes.reduce_add())
    });
    assert_eq!(out, [3.0, 3.0]);

    let mut out = [];
    map(&[], &mut out, |lanes| lanes);
}

#[test]
fn zip_map_pairs_lanes_and_zeroes_remainder() {
    let mut out = [0.0; 5];
    zip_map(
        &[1.0, 2.0, 3.0, 4.0, 5.0],
        &[10.0, 20.0, 30.0, 40.0, 50.0],
        &mut out,
        |a, b| a + b,
    );
    assert_eq!(out, [11.0, 22.0, 33.0, 44.0, 55.0]);

    let mut out = [0.0; 2];
    zip_map(&[1.0, 2.0], &[3.0, 4.0], &mut out, |a, b| {
        WideSmp::splat((a + b).reduce_add())
    });
    assert_eq!(out, [10.0, 10.0]);

    let mut out = [];
    zip_map(&[], &[], &mut out, |a, _b| a);
}

#[test]
fn zip3_map_triples_lanes_and_zeroes_remainder() {
    let mut out = [0.0; 5];
    zip3_map(
        &[1.0, 2.0, 3.0, 4.0, 5.0],
        &[10.0, 20.0, 30.0, 40.0, 50.0],
        &[100.0, 200.0, 300.0, 400.0, 500.0],
        &mut out,
        |a, b, c| a + b + c,
    );
    assert_eq!(out, [111.0, 222.0, 333.0, 444.0, 555.0]);

    let mut out = [0.0; 2];
    zip3_map(
        &[1.0, 2.0],
        &[3.0, 4.0],
        &[5.0, 6.0],
        &mut out,
        |a, b, c| WideSmp::splat((a + b + c).reduce_add()),
    );
    assert_eq!(out, [21.0, 21.0]);

    let mut out = [];
    zip3_map(&[], &[], &[], &mut out, |a, _, _| a);
}

#[test]
fn fill_writes_groups_and_partial_tail() {
    let mut out = [0.0; 5];
    let mut n = 0.0;
    fill(&mut out, || {
        let lanes = successive(n);
        n += SIMD_LANES as f32;
        lanes
    });
    assert_eq!(out, [0.0, 1.0, 2.0, 3.0, 4.0]);
    assert_eq!(n, out.len().div_ceil(SIMD_LANES) as f32 * SIMD_LANES as f32);

    let mut out = [0.0; 2];
    n = 0.0;
    fill(&mut out, || {
        let lanes = successive(n);
        n += SIMD_LANES as f32;
        lanes
    });
    assert_eq!(out, [0.0, 1.0]);
    assert_eq!(n, SIMD_LANES as f32);

    let mut out = [];
    fill(&mut out, || panic!("empty output"));
}

#[test]
fn map_in_place_matches_map() {
    let samples = [1.0, 2.0, 3.0, 4.0, 5.0];
    let mut separate = [0.0; 5];
    let mut inplace = samples;

    let apply = |lanes: WideSmp| lanes + WideSmp::splat(10.0);

    map(&samples, &mut separate, apply);
    map_in_place(&mut inplace, apply);

    assert_eq!(inplace, separate);
}

#[test]
fn zip_map_in_place_matches_zip_map() {
    let a = [1.0, 2.0, 3.0, 4.0, 5.0];
    let b = [10.0, 20.0, 30.0, 40.0, 50.0];
    let mut separate = [0.0; 5];
    let mut inplace = a;

    let apply = |a: WideSmp, b: WideSmp| a + b;

    zip_map(&a, &b, &mut separate, apply);
    zip_map_in_place(&mut inplace, &b, apply);

    assert_eq!(inplace, separate);
}

#[test]
fn lane_refs_borrows_each_full_lane() {
    let lanes = [
        vec![1.0, 2.0].into_boxed_slice(),
        vec![3.0, 4.0].into_boxed_slice(),
        vec![5.0, 6.0].into_boxed_slice(),
        vec![7.0, 8.0].into_boxed_slice(),
    ];

    assert_eq!(
        lane_refs(&lanes),
        [
            &[1.0, 2.0][..],
            &[3.0, 4.0][..],
            &[5.0, 6.0][..],
            &[7.0, 8.0][..],
        ]
    );
}

#[test]
fn load_lanes_reads_one_sample_of_each_lane() {
    let lanes = [
        [0.0, 1.0, 10.0],
        [2.0, 3.0, 20.0],
        [4.0, 5.0, 30.0],
        [6.0, 7.0, 40.0],
    ];
    let refs = lanes.each_ref().map(|lane| &lane[..]);

    assert_eq!(load_lanes(refs, 2).to_array(), [10.0, 20.0, 30.0, 40.0]);
}

#[test]
fn store_lanes_writes_one_sample_of_each_lane() {
    let mut lanes = [[0.0; 4], [1.0; 4], [2.0; 4], [3.0; 4]];
    let mut refs = lanes.each_mut().map(|lane| &mut lane[..]);

    store_lanes(&mut refs, 2, [10.0, 20.0, 30.0, 40.0]);

    assert_eq!(lanes[0], [0.0, 0.0, 10.0, 0.0]);
    assert_eq!(lanes[1], [1.0, 1.0, 20.0, 1.0]);
    assert_eq!(lanes[2], [2.0, 2.0, 30.0, 2.0]);
    assert_eq!(lanes[3], [3.0, 3.0, 40.0, 3.0]);
}
