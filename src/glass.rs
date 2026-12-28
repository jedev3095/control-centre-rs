use rayon::prelude::*;

/// CPU screen snapshot as raw BGRA pixels, plus the liquid-glass lens refraction drawn from it.
pub struct Snapshot {
    pub width: usize,
    pub height: usize,
    pub pixels: Vec<u8>,
}

impl Snapshot {
    /// Shrinks BGRA source image, box blurs three times (close to Gaussian), and grades colour.
    pub fn make(
        source_bgra: &[u8],
        src_w: usize,
        src_h: usize,
        shrink: usize,
        radius: usize,
        saturation: f64,
        gain: f64,
        lift: f64,
    ) -> Self {
        let w = (src_w / shrink.max(1)).max(1);
        let h = (src_h / shrink.max(1)).max(1);
        let mut px = vec![0u8; w * h * 4];

        // High-quality bilinear downsample with mirror/clamp edge sampling.
        px.par_chunks_mut(w * 4).enumerate().for_each(|(y, row)| {
            let sy = ((y as f64 + 0.5) * (src_h as f64 / h as f64) - 0.5)
                .clamp(0.0, (src_h.saturating_sub(1)) as f64);
            let y0 = sy.floor() as usize;
            let y1 = (y0 + 1).min(src_h - 1);
            let fy = sy - y0 as f64;
            for x in 0..w {
                let sx = ((x as f64 + 0.5) * (src_w as f64 / w as f64) - 0.5)
                    .clamp(0.0, (src_w.saturating_sub(1)) as f64);
                let x0 = sx.floor() as usize;
                let x1 = (x0 + 1).min(src_w - 1);
                let fx = sx - x0 as f64;

                let i00 = (y0 * src_w + x0) * 4;
                let i10 = (y0 * src_w + x1) * 4;
                let i01 = (y1 * src_w + x0) * 4;
                let i11 = (y1 * src_w + x1) * 4;
                let dst = x * 4;
                for c in 0..3 {
                    let top = source_bgra[i00 + c] as f64 * (1.0 - fx)
                        + source_bgra[i10 + c] as f64 * fx;
                    let bot = source_bgra[i01 + c] as f64 * (1.0 - fx)
                        + source_bgra[i11 + c] as f64 * fx;
                    row[dst + c] = (top * (1.0 - fy) + bot * fy).round().clamp(0.0, 255.0) as u8;
                }
                row[dst + 3] = 255;
            }
        });

        let mut other = vec![0u8; px.len()];
        let r = radius as isize;
        for _ in 0..3 {
            box_blur_h(&px, &mut other, w, h, r);
            box_blur_v(&other, &mut px, w, h, r);
        }

        px.par_chunks_mut(4).for_each(|p| {
            let grey = 0.114 * p[0] as f64 + 0.587 * p[1] as f64 + 0.299 * p[2] as f64;
            for c in 0..3 {
                p[c] = ((grey + (p[c] as f64 - grey) * saturation) * gain + lift)
                    .clamp(0.0, 255.0) as u8;
            }
            p[3] = 255;
        });

        Self {
            width: w,
            height: h,
            pixels: px,
        }
    }

    #[inline]
    fn sample(&self, x: f64, y: f64, channel: usize) -> f64 {
        let max_x = (self.width as f64 - 1.001).max(0.0);
        let max_y = (self.height as f64 - 1.001).max(0.0);
        let x = (x - 0.5).clamp(0.0, max_x);
        let y = (y - 0.5).clamp(0.0, max_y);
        let ix = x as usize;
        let iy = y as usize;
        let i = (iy * self.width + ix) * 4 + channel;
        let right = if self.width > 1 { 4 } else { 0 };
        let down = if self.height > 1 { self.width * 4 } else { 0 };
        let fx = x - ix as f64;
        let fy = y - iy as f64;
        let p00 = self.pixels[i] as f64;
        let p10 = self.pixels[i + right] as f64;
        let p01 = self.pixels[i + down] as f64;
        let p11 = self.pixels[i + down + right] as f64;
        let top = p00 + (p10 - p00) * fx;
        let bottom = p01 + (p11 - p01) * fx;
        top + (bottom - top) * fy
    }

    /// Renders a rounded slab of liquid glass lying on the screen (premultiplied BGRA).
    pub fn lens(
        &self,
        area_x: f64,
        area_y: f64,
        area_w: f64,
        area_h: f64,
        screen_w: f64,
        screen_h: f64,
        radius: f64,
        bevel: f64,
        density: f64,
    ) -> (usize, usize, Vec<u8>) {
        let w = (area_w * density).round().max(1.0) as usize;
        let h = (area_h * density).round().max(1.0) as usize;
        let r = (radius * density).min(w.min(h) as f64 / 2.0);
        let b = (bevel * density).min(w.min(h) as f64 / 2.0).max(1.0);
        let to_x = self.width as f64 / screen_w.max(1.0);
        let to_y = self.height as f64 / screen_h.max(1.0);
        let mut result = vec![0u8; w * h * 4];

        result
            .par_chunks_mut(w * 4)
            .enumerate()
            .for_each(|(y, row)| {
                let cy = y as f64 + 0.5 - h as f64 / 2.0;
                for x in 0..w {
                    let cx = x as f64 + 0.5 - w as f64 / 2.0;
                    let qx = cx.abs() - (w as f64 / 2.0 - r);
                    let qy = cy.abs() - (h as f64 / 2.0 - r);
                    let (d, mut nx, mut ny) = if qx > 0.0 && qy > 0.0 {
                        let len = (qx * qx + qy * qy).sqrt();
                        (len - r, qx / len, qy / len)
                    } else if qx > qy {
                        (qx - r, 1.0, 0.0)
                    } else {
                        (qy - r, 0.0, 1.0)
                    };
                    nx *= sign_zero(cx);
                    ny *= sign_zero(cy);

                    let alpha = (0.5 - d).clamp(0.0, 1.0);
                    if alpha <= 0.0 {
                        continue;
                    }
                    let depth = (-d).max(0.0);
                    let edge = (1.0 - depth / b).max(0.0);
                    let bend = edge * edge * edge * b * 1.5;

                    let facing = (nx * -0.6 + ny * -0.8).abs();
                    let rim = (-depth / (1.1 * density)).exp()
                        * (0.12 + 0.62 * facing * facing * facing);
                    let glow = edge * edge * (0.03 + 0.11 * facing);
                    let light = (rim + glow).min(1.0);

                    let o = x * 4;
                    for c in 0..3 {
                        let k = bend * (1.0 + (c as f64 - 1.0) * 0.12);
                        let sx = area_x + (x as f64 + 0.5 + nx * k) / density;
                        let sy = area_y + (y as f64 + 0.5 + ny * k) / density;
                        let mut v = self.sample(sx * to_x, sy * to_y, c);
                        v += (255.0 - v) * light;
                        row[o + c] = (v * alpha).clamp(0.0, 255.0) as u8;
                    }
                    row[o + 3] = (255.0 * alpha).clamp(0.0, 255.0) as u8;
                }
            });

        (w, h, result)
    }
}

#[inline]
fn sign_zero(v: f64) -> f64 {
    if v > 0.0 {
        1.0
    } else if v < 0.0 {
        -1.0
    } else {
        0.0
    }
}

fn box_blur_h(src: &[u8], dst: &mut [u8], w: usize, _h: usize, radius: isize) {
    let count = (radius * 2 + 1) as i32;
    let w_i = w as isize;
    dst.par_chunks_mut(w * 4).enumerate().for_each(|(y, out_row)| {
        let base = y * w * 4;
        for c in 0..4 {
            let mut sum = 0i32;
            for k in -radius..=radius {
                let x = k.clamp(0, w_i - 1) as usize;
                sum += src[base + x * 4 + c] as i32;
            }
            for i in 0..w {
                out_row[i * 4 + c] = (sum / count) as u8;
                let add_x = (i as isize + radius + 1).min(w_i - 1) as usize;
                let sub_x = (i as isize - radius).max(0) as usize;
                sum += src[base + add_x * 4 + c] as i32 - src[base + sub_x * 4 + c] as i32;
            }
        }
    });
}

fn box_blur_v(src: &[u8], dst: &mut [u8], w: usize, h: usize, radius: isize) {
    let count = (radius * 2 + 1) as i32;
    let h_i = h as isize;
    let row_stride = w * 4;
    // Process columns in parallel strips by copying column-wise into dst safely via disjoint rows?
    // Even faster & cache-friendly: process chunks of columns or parallelize over x using raw ptr,
    // or transpose-free parallel over columns. Let's use clean safe parallel over vertical bands?
    // Actually, for 480x270 (quarter 1080p), a simple transpose or Unsafe Sync wrapper is instant.
    let dst_addr = dst.as_mut_ptr() as usize;
    (0..w).into_par_iter().for_each(|x| {
        let col = x * 4;
        for c in 0..4 {
            let mut sum = 0i32;
            for k in -radius..=radius {
                let y = k.clamp(0, h_i - 1) as usize;
                sum += src[y * row_stride + col + c] as i32;
            }
            for i in 0..h {
                unsafe {
                    *(dst_addr as *mut u8).add(i * row_stride + col + c) = (sum / count) as u8;
                }
                let add_y = (i as isize + radius + 1).min(h_i - 1) as usize;
                let sub_y = (i as isize - radius).max(0) as usize;
                sum += src[add_y * row_stride + col + c] as i32
                    - src[sub_y * row_stride + col + c] as i32;
            }
        }
    });
}
