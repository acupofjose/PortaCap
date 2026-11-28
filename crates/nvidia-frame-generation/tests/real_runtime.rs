//! Checks against the real NVIDIA runtime. They need an NVIDIA card and the runtime, so they
//! are ignored by default. To run them (PowerShell):
//!
//! ```text
//! $env:PORTACAP_NVIDIA_RUNTIME = "<folder holding NVVideoEffects.dll>"
//! cargo test -p nvidia-frame-generation -- --ignored
//! ```

#![cfg(target_os = "windows")]

use std::path::PathBuf;

use capture_core::{ColourRange, Nv12Image};
use nvidia_frame_generation::FrameGenerator;

/// Side of the moving square, in pixels.
const SQUARE_SIDE: usize = 160;

fn generator() -> FrameGenerator {
    let folder = std::env::var_os("PORTACAP_NVIDIA_RUNTIME")
        .map(PathBuf::from)
        .expect("set PORTACAP_NVIDIA_RUNTIME to the runtime folder");
    FrameGenerator::load(&folder).expect("the runtime loads")
}

/// A picture of one colour.
fn plain(width: usize, height: usize, [luma, cb, cr]: [u8; 3]) -> Nv12Image {
    let mut bytes = vec![luma; width * height];
    bytes.extend([cb, cr].into_iter().cycle().take(width * height / 2));
    Nv12Image::new(width, height, bytes.into()).expect("valid picture")
}

/// A brightness for one block of the square that does not repeat as the square moves, so
/// there is only one way to match two pictures of it.
fn speckle(column: usize, row: usize) -> u8 {
    let mixed = (column * 73 + row * 151 + column * row * 37) % 23;
    120 + (mixed as u8) * 5
}

/// A patterned grey background with a speckled square whose left edge is at `square_left`.
fn scene(width: usize, height: usize, square_left: usize) -> Nv12Image {
    let square_top = (height - SQUARE_SIDE) / 2;
    let luma_at = |index: usize| {
        let (x, y) = (index % width, index / width);
        let is_in_square = (square_left..square_left + SQUARE_SIDE).contains(&x)
            && (square_top..square_top + SQUARE_SIDE).contains(&y);
        if is_in_square {
            speckle((x - square_left) / 10, (y - square_top) / 10)
        } else if (x / 32 + y / 32) % 2 == 0 {
            60
        } else {
            90
        }
    };
    let mut bytes: Vec<u8> = (0..width * height).map(luma_at).collect();
    bytes.resize(Nv12Image::byte_length(width, height), 128);
    Nv12Image::new(width, height, bytes.into()).expect("valid picture")
}

/// Mean difference between two sets of samples, in levels.
fn mean_difference(first: &[u8], second: &[u8]) -> f64 {
    assert_eq!(first.len(), second.len());
    let total: u64 = first.iter().zip(second).map(|(&a, &b)| u64::from(a.abs_diff(b))).sum();
    total as f64 / first.len() as f64
}

/// The brightness samples the square passes over between the two pictures.
fn square_path(picture: &Nv12Image) -> Vec<u8> {
    let square_top = (picture.height() - SQUARE_SIDE) / 2;
    let rows = picture.luma().chunks(picture.width()).skip(square_top).take(SQUARE_SIDE);
    rows.flat_map(|row| row[400..440 + SQUARE_SIDE].iter().copied()).collect()
}

#[test]
#[ignore = "needs an NVIDIA graphics card and the NVIDIA runtime"]
fn colours_come_back_unchanged_in_both_ranges() {
    let mut generator = generator();
    for range in [ColourRange::Video, ColourRange::Full] {
        let picture = plain(1280, 720, [120, 90, 170]).with_colour_range(range);
        let between = generator.picture_between(&picture, &picture).expect("a picture");
        assert_eq!((between.width(), between.height()), (1280, 720));
        assert_eq!(between.colour_range(), range);
        let luma_change = mean_difference(between.luma(), picture.luma());
        let chroma_change = mean_difference(between.chroma(), picture.chroma());
        assert!(luma_change < 3.0, "{range:?}: luma changed by {luma_change}");
        assert!(chroma_change < 3.0, "{range:?}: chroma changed by {chroma_change}");
    }
}

#[test]
#[ignore = "needs an NVIDIA graphics card and the NVIDIA runtime"]
fn a_moving_square_lands_halfway() {
    let mut generator = generator();
    // Two sizes in turn, so the model is loaded again for the second.
    for (width, height) in [(1280, 720), (1920, 1080)] {
        let (earlier, newer) = (scene(width, height, 400), scene(width, height, 440));
        let halfway = scene(width, height, 420);
        let between = generator.picture_between(&earlier, &newer).expect("a picture");
        let expected = square_path(&halfway);
        let error = mean_difference(&square_path(&between), &expected);
        let blend: Vec<u8> = square_path(&earlier)
            .into_iter()
            .zip(square_path(&newer))
            .map(|(before, after)| before.midpoint(after))
            .collect();
        for (name, other) in [
            ("earlier picture", square_path(&earlier)),
            ("newer picture", square_path(&newer)),
            ("blend", blend),
        ] {
            let other_error = mean_difference(&other, &expected);
            assert!(
                error < other_error / 2.0,
                "{width}x{height}: {error} from halfway, the {name} {other_error}"
            );
        }
    }
}

#[test]
#[ignore = "needs an NVIDIA graphics card and the NVIDIA runtime"]
fn pictures_of_different_sizes_are_refused() {
    let mut generator = generator();
    let (small, large) = (plain(640, 360, [100, 128, 128]), plain(1280, 720, [100, 128, 128]));
    assert!(generator.picture_between(&small, &large).is_err());
}
