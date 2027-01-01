//! Perspective dewarp of a detected document quad.

use image::{Rgb, RgbImage};

pub fn rectify(src: &RgbImage) -> RgbImage {
    let Some(corners) = detect_quad(src) else {
        return src.clone();
    };
    warp_quad(src, corners).unwrap_or_else(|| src.clone())
}

fn detect_quad(src: &RgbImage) -> Option<[(f64, f64); 4]> {
    let width = src.width() as usize;
    let height = src.height() as usize;
    if width < 8 || height < 8 {
        return None;
    }
    let mut bright = vec![false; width * height];
    for (index, pixel) in src.pixels().enumerate() {
        let [red, green, blue] = pixel.0;
        let luma = (u16::from(red) * 77 + u16::from(green) * 150 + u16::from(blue) * 29) / 256;
        bright[index] = luma > 140;
    }
    let component = largest_component(&bright, width, height);
    extreme_corners(&component, width, height)
}

fn largest_component(bright: &[bool], width: usize, height: usize) -> Vec<bool> {
    let mut seen = vec![false; bright.len()];
    let mut best = Vec::new();
    let mut best_count = 0usize;
    for start in 0..bright.len() {
        if !bright[start] || seen[start] {
            continue;
        }
        let mut stack = vec![start];
        let mut cells = Vec::new();
        seen[start] = true;
        while let Some(index) = stack.pop() {
            cells.push(index);
            let x = index % width;
            let y = index / width;
            for (nx, ny) in [
                (x + 1, y),
                (x.wrapping_sub(1), y),
                (x, y + 1),
                (x, y.wrapping_sub(1)),
            ] {
                if nx >= width || ny >= height {
                    continue;
                }
                let next = ny * width + nx;
                if bright[next] && !seen[next] {
                    seen[next] = true;
                    stack.push(next);
                }
            }
        }
        if cells.len() > best_count {
            best_count = cells.len();
            best = cells;
        }
    }
    let mut mask = vec![false; bright.len()];
    for index in best {
        mask[index] = true;
    }
    mask
}

fn extreme_corners(mask: &[bool], width: usize, _height: usize) -> Option<[(f64, f64); 4]> {
    let mut points = Vec::new();
    for (index, on) in mask.iter().copied().enumerate() {
        if on {
            points.push((index % width, index / width));
        }
    }
    if points.len() < 16 {
        return None;
    }
    let pick = |score: fn(usize, usize) -> i64| {
        points
            .iter()
            .copied()
            .max_by_key(|(x, y)| score(*x, *y))
            .map(|(x, y)| (x as f64, y as f64))
    };
    let corners = [
        pick(|x, y| -(x as i64) - y as i64)?,
        pick(|x, y| x as i64 - y as i64)?,
        pick(|x, y| x as i64 + y as i64)?,
        pick(|x, y| -(x as i64) + y as i64)?,
    ];
    is_convex(corners).then_some(corners)
}

fn is_convex(corners: [(f64, f64); 4]) -> bool {
    let mut sign = 0f64;
    for index in 0..4 {
        let (ax, ay) = corners[index];
        let (bx, by) = corners[(index + 1) % 4];
        let (cx, cy) = corners[(index + 2) % 4];
        let cross = (bx - ax) * (cy - by) - (by - ay) * (cx - bx);
        if sign == 0.0 {
            sign = cross;
        } else if sign * cross < 0.0 {
            return false;
        }
    }
    sign.abs() > 1.0
}

fn warp_quad(src: &RgbImage, corners: [(f64, f64); 4]) -> Option<RgbImage> {
    let width = distance(corners[0], corners[1]).max(distance(corners[3], corners[2]));
    let height = distance(corners[0], corners[3]).max(distance(corners[1], corners[2]));
    let _edge = (width, height);
    let width = width.round().clamp(1.0, 4096.0) as u32;
    let height = height.round().clamp(1.0, 4096.0) as u32;
    let homography = homography(
        &[
            (0.0, 0.0),
            (f64::from(width - 1), 0.0),
            (f64::from(width - 1), f64::from(height - 1)),
            (0.0, f64::from(height - 1)),
        ],
        &corners,
    )?;
    let mut out = RgbImage::new(width, height);
    for y in 0..height {
        for x in 0..width {
            let (sx, sy) = apply(&homography, f64::from(x), f64::from(y))?;
            out.put_pixel(x, y, sample(src, sx, sy));
        }
    }
    Some(out)
}

fn homography(from: &[(f64, f64); 4], to: &[(f64, f64); 4]) -> Option<[f64; 9]> {
    let mut matrix = [[0.0; 9]; 8];
    for (index, ((x, y), (u, v))) in from.iter().zip(to.iter()).enumerate() {
        let row = index * 2;
        matrix[row] = [*x, *y, 1.0, 0.0, 0.0, 0.0, -u * x, -u * y, *u];
        matrix[row + 1] = [0.0, 0.0, 0.0, *x, *y, 1.0, -v * x, -v * y, *v];
    }
    let solved = gauss(matrix)?;
    Some([
        solved[0], solved[1], solved[2], solved[3], solved[4], solved[5], solved[6], solved[7], 1.0,
    ])
}

fn gauss(mut matrix: [[f64; 9]; 8]) -> Option<[f64; 8]> {
    for col in 0..8 {
        let pivot = (col..8)
            .max_by(|&left, &right| matrix[left][col].abs().total_cmp(&matrix[right][col].abs()))?;
        if matrix[pivot][col].abs() < 1e-9 {
            return None;
        }
        matrix.swap(col, pivot);
        let scale = matrix[col][col];
        for value in &mut matrix[col] {
            *value /= scale;
        }
        for row in 0..8 {
            if row == col {
                continue;
            }
            let factor = matrix[row][col];
            for column in col..9 {
                matrix[row][column] -= factor * matrix[col][column];
            }
        }
    }
    Some(std::array::from_fn(|index| matrix[index][8]))
}

fn apply(h: &[f64; 9], x: f64, y: f64) -> Option<(f64, f64)> {
    let denom = h[6] * x + h[7] * y + h[8];
    if denom.abs() < 1e-9 {
        return None;
    }
    Some((
        (h[0] * x + h[1] * y + h[2]) / denom,
        (h[3] * x + h[4] * y + h[5]) / denom,
    ))
}

fn sample(src: &RgbImage, x: f64, y: f64) -> Rgb<u8> {
    let x = x.clamp(0.0, f64::from(src.width().saturating_sub(1)));
    let y = y.clamp(0.0, f64::from(src.height().saturating_sub(1)));
    let x0 = x.floor() as u32;
    let y0 = y.floor() as u32;
    let x1 = (x0 + 1).min(src.width() - 1);
    let y1 = (y0 + 1).min(src.height() - 1);
    let dx = (x - f64::from(x0)) as f32;
    let dy = (y - f64::from(y0)) as f32;
    let mix =
        |a: u8, b: u8, t: f32| (f32::from(a) + (f32::from(b) - f32::from(a)) * t).round() as u8;
    let p00 = src.get_pixel(x0, y0).0;
    let p10 = src.get_pixel(x1, y0).0;
    let p01 = src.get_pixel(x0, y1).0;
    let p11 = src.get_pixel(x1, y1).0;
    Rgb([
        mix(mix(p00[0], p10[0], dx), mix(p01[0], p11[0], dx), dy),
        mix(mix(p00[1], p10[1], dx), mix(p01[1], p11[1], dx), dy),
        mix(mix(p00[2], p10[2], dx), mix(p01[2], p11[2], dx), dy),
    ])
}

fn distance(start: (f64, f64), end: (f64, f64)) -> f64 {
    let dx = end.0 - start.0;
    let dy = end.1 - start.1;
    (dx * dx + dy * dy).sqrt()
}
