//! Native port of Search/companions/dock/control-zone.js.
//!
//! The displayed feather and the opaque optical sampling image are deliberately
//! different, exactly as ControlZone.draw()/backing() are in the Electron skin.
//! The group shadow is drawn separately by the native GPU compositor, above this
//! layer and below the controls; it never enters the optical sampling image.

pub const ZONE_SIGMA: f32 = 2.7;
pub const ZONE_FEATHER: f32 = 40.0;
pub const ZONE_INSET: f32 = 20.0;
pub const ZONE_LEVELS: usize = 4;
pub const SHADOW_OPACITY: f32 = 0.0992;
pub const SHADOW_SIGMA: f32 = 46.5;
pub const SHADOW_RADIUS: f32 = 40.0;
pub const SHADOW_EXTENT: f32 = 200.0;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}

/// The CSS `.cc-group-shadow` bounds before its Gaussian filter.
pub fn group_shadow_rect(group: Rect) -> Rect {
    Rect { x: group.x - 49.0, y: group.y - 49.0 + 36.0,
        width: group.width + 98.0, height: group.height + 98.0 }
}

pub struct Zone {
    /// Straight RGBA, identical dimensions/origin to the input scene. This is
    /// the opaque ControlZone.backing() used by each control's refracting lens.
    pub sample_rgba: Vec<u8>,
    /// Premultiplied BGRA, same dimensions/origin. Composite over the clean
    /// scene before the separate group shadow and control material layers.
    pub overlay_bgra: Vec<u8>,
}

#[derive(Clone, Copy)]
struct Mask {
    lower: u8,
    lower_weight: u8,
    reveal: u8,
}

/// Scene-independent mask/blur-kernel preparation. Keep this across captured
/// frames while the group, monitor crop, density and menu-bar clip stay fixed.
pub struct PreparedScene {
    width: usize,
    height: usize,
    left: usize,
    top: usize,
    zone_width: usize,
    zone_height: usize,
    masks: Vec<Mask>,
    kernels: Vec<Vec<f32>>,
}

fn smooth(t: f32) -> f32 { t * t * (3.0 - 2.0 * t) }
fn byte(v: f32) -> u8 { v.round().clamp(0.0, 255.0) as u8 }

/// A normalized standard Gaussian, truncated at the same four-sigma guard
/// allocated by control-zone.js. Browser/Skia and D2D may rasterize the filter
/// differently; the port preserves sigma, masks and compositing, not a claim
/// of byte-identical browser implementation details.
fn gaussian_kernel(sigma: f32) -> Vec<f32> {
    if sigma < 0.001 { return vec![1.0]; }
    let radius = (sigma * 4.0).ceil() as i32;
    let mut kernel: Vec<f32> = (-radius..=radius)
        .map(|x| (-0.5 * (x as f32 / sigma).powi(2)).exp()).collect();
    let sum: f32 = kernel.iter().sum();
    for value in &mut kernel { *value /= sum; }
    kernel
}

impl PreparedScene {
    /// `group` and `clip_top` are logical coordinates relative to the input
    /// scene crop. `clip_top` is the menu bar's lower edge, not the crop's top.
    pub fn new(width: u32, height: u32, dpr: f32, group: Rect, clip_top: f32) -> Option<Self> {
        if width == 0 || height == 0 || width > 16384 || height > 16384
            || ![dpr, group.x, group.y, group.width, group.height, clip_top].iter().all(|v| v.is_finite())
            || !(0.5..=8.0).contains(&dpr) || group.width <= 0.0 || group.height <= 0.0 {
            return None;
        }
        let len = (width as usize).checked_mul(height as usize)?.checked_mul(4)?;
        if len > 256 * 1024 * 1024 { return None; }
        let left = ((group.x - ZONE_FEATHER) * dpr).floor().clamp(0.0, width as f32) as usize;
        let top = ((group.y - ZONE_FEATHER) * dpr).floor().clamp(0.0, height as f32) as usize;
        let right = ((group.x + group.width + ZONE_FEATHER) * dpr).ceil().clamp(0.0, width as f32) as usize;
        let bottom = ((group.y + group.height + ZONE_FEATHER) * dpr).ceil().clamp(0.0, height as f32) as usize;
        let zone_width = right.saturating_sub(left);
        let zone_height = bottom.saturating_sub(top);
        let mut masks = Vec::with_capacity(zone_width.checked_mul(zone_height)?);
        for y in top..bottom { for x in left..right {
            // The source computes its mask at x/density,y/density, rather
            // than moving the feather by an extra half physical pixel.
            let (lx, ly) = (x as f32 / dpr - group.x, y as f32 / dpr - group.y);
            let outside = (-lx).max(0.0).max(lx - group.width)
                .hypot((-ly).max(0.0).max(ly - group.height));
            let inside = lx.min(ly).min(group.width - lx).min(group.height - ly);
            let distance = if inside < 0.0 { -outside } else { inside };
            let u = ((distance + ZONE_FEATHER) / (ZONE_FEATHER + ZONE_INSET)).clamp(0.0, 1.0)
                .min(((y as f32 / dpr - clip_top) / ZONE_FEATHER).clamp(0.0, 1.0));
            let t = smooth(u) * ZONE_LEVELS as f32;
            let lower = t.floor() as u8;
            let lower_weight = byte((1.0 - (t - lower as f32)) * 255.0);
            let mask_zero = if lower == 0 { lower_weight } else { 0 };
            masks.push(Mask { lower, lower_weight, reveal: 255 - mask_zero });
        }}
        let kernels = (0..=ZONE_LEVELS).map(|level| {
            gaussian_kernel(ZONE_SIGMA * dpr * level as f32 / ZONE_LEVELS as f32)
        }).collect();
        Some(Self { width: width as usize, height: height as usize, left, top,
            zone_width, zone_height, masks, kernels })
    }

    /// Reconstruct one filtered level from the original clean scene. Levels
    /// are not successively blurred: Electron filters its original input at
    /// sigma*(level/4) separately and blends only the adjacent levels.
    fn level(&self, scene: &[u8], kernel: &[f32]) -> Vec<[u8; 3]> {
        let radius = kernel.len() / 2;
        if radius == 0 {
            return (0..self.zone_height).flat_map(|y| (0..self.zone_width).map(move |x| {
                let at = ((self.top + y) * self.width + self.left + x) * 4;
                [scene[at], scene[at + 1], scene[at + 2]]
            })).collect();
        }
        let rows = self.zone_height + 2 * radius;
        let mut horizontal = vec![[0.0f32; 3]; self.zone_width * rows];
        for y in 0..rows {
            let sy = (self.top as isize + y as isize - radius as isize).clamp(0, self.height as isize - 1) as usize;
            for x in 0..self.zone_width {
                let pixel = &mut horizontal[y * self.zone_width + x];
                for (tap, weight) in kernel.iter().enumerate() {
                    let sx = (self.left as isize + x as isize + tap as isize - radius as isize)
                        .clamp(0, self.width as isize - 1) as usize;
                    let at = (sy * self.width + sx) * 4;
                    for c in 0..3 { pixel[c] += scene[at + c] as f32 * weight; }
                }
            }
        }
        let mut output = vec![[0u8; 3]; self.zone_width * self.zone_height];
        for y in 0..self.zone_height { for x in 0..self.zone_width {
            let mut pixel = [0.0f32; 3];
            for (tap, weight) in kernel.iter().enumerate() {
                let input = horizontal[(y + tap) * self.zone_width + x];
                for c in 0..3 { pixel[c] += input[c] * weight; }
            }
            output[y * self.zone_width + x] = pixel.map(byte);
        }}
        output
    }

    pub fn apply(&self, scene: &[u8]) -> Option<Zone> {
        let length = self.width.checked_mul(self.height)?.checked_mul(4)?;
        if scene.len() != length { return None; }
        let mut sample_rgba = scene.to_vec();
        let mut overlay_bgra = vec![0; length];
        if self.zone_width == 0 || self.zone_height == 0 { return Some(Zone { sample_rgba, overlay_bgra }); }
        // Only five complete filtered levels exist; all masks and Gaussian
        // weights were prepared independently of the captured scene pixels.
        // Cada nível lê o mesmo fundo limpo e escreve seu próprio buffer. Resolver
        // os quatro Gaussianos em paralelo preserva a ordem e os bytes da mistura.
        let levels: Vec<_> = std::thread::scope(|scope| {
            let jobs=self.kernels.iter().map(|kernel|scope.spawn(move ||self.level(scene,kernel))).collect::<Vec<_>>();
            jobs.into_iter().map(|job|job.join().expect("control-zone worker panicked")).collect()
        });
        for y in 0..self.zone_height { for x in 0..self.zone_width {
            let local = y * self.zone_width + x;
            let mask = self.masks[local];
            let lower = mask.lower as usize;
            let upper = (lower + 1).min(ZONE_LEVELS);
            let at = ((self.top + y) * self.width + self.left + x) * 4;
            for c in 0..3 {
                let value = if lower == upper { levels[lower][local][c] } else {
                    let a = u32::from(levels[lower][local][c]) * u32::from(mask.lower_weight);
                    let b = u32::from(levels[upper][local][c]) * u32::from(255 - mask.lower_weight);
                    ((a + b + 127) / 255) as u8
                };
                sample_rgba[at + c] = value;
                overlay_bgra[at + 2 - c] = ((u32::from(value) * u32::from(mask.reveal) + 127) / 255) as u8;
            }
            // Captured desktop inputs are opaque. Retain the input alpha in
            // the sampling buffer; the displayed feather alone controls alpha.
            overlay_bgra[at + 3] = mask.reveal;
        }}
        Some(Zone { sample_rgba, overlay_bgra })
    }
}

pub fn preprocess(scene: &[u8], width: u32, height: u32, dpr: f32, group: Rect, clip_top: f32) -> Option<Zone> {
    PreparedScene::new(width, height, dpr, group, clip_top)?.apply(scene)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn group() -> Rect { Rect { x: 42.0, y: 40.0, width: 48.0, height: 62.0 } }

    #[test]
    fn source_shadow_tokens_and_geometry_are_preserved() {
        let r = group_shadow_rect(group());
        assert_eq!(r, Rect { x: -7.0, y: 27.0, width: 146.0, height: 160.0 });
        assert_eq!((SHADOW_OPACITY, SHADOW_SIGMA, SHADOW_RADIUS, SHADOW_EXTENT), (0.0992, 46.5, 40.0, 200.0));
    }

    #[test]
    fn constant_backdrop_remains_constant_and_overlay_is_premultiplied() {
        for dpr in [1.0, 1.5, 2.0] {
            let (w, h) = ((140.0 * dpr) as u32, (150.0 * dpr) as u32);
            let scene: Vec<u8> = [37, 123, 211, 255].into_iter().cycle().take(w as usize * h as usize * 4).collect();
            let zone = preprocess(&scene, w, h, dpr, group(), 0.0).unwrap();
            assert_eq!(zone.sample_rgba, scene, "a neutral blur must not tint or darken a constant backdrop");
            for pixel in zone.overlay_bgra.chunks_exact(4) {
                assert!(pixel[..3].iter().all(|c| *c <= pixel[3]));
            }
        }
    }

    #[test]
    fn menubar_boundary_is_clear_and_unrelated_pixels_are_untouched() {
        let (w, h) = (140, 150);
        let mut scene = vec![255u8; w * h * 4];
        for y in 0..h { for x in 0..w {
            let at = (y * w + x) * 4;
            scene[at..at+3].fill(if (x / 3 + y / 3) % 2 == 0 { 0 } else { 255 });
        }}
        let zone = preprocess(&scene, w as u32, h as u32, 1.0, group(), 28.0).unwrap();
        for y in 0..=28 { for x in 0..w {
            assert_eq!(zone.overlay_bgra[(y*w+x)*4+3], 0, "no blurred strip at/above menubar bottom");
        }}
        assert_eq!(&zone.sample_rgba[0..4], &scene[0..4]);
        assert!(zone.overlay_bgra.chunks_exact(4).any(|p| p[3] == 255));
        assert_ne!(zone.sample_rgba, scene, "structured content must actually be diffused");
    }

    #[test]
    fn malformed_inputs_are_rejected_and_offscreen_groups_do_not_paint() {
        assert!(PreparedScene::new(0, 2, 1.0, group(), 0.0).is_none());
        assert!(PreparedScene::new(2, 2, f32::NAN, group(), 0.0).is_none());
        assert!(preprocess(&[], 2, 2, 1.0, group(), 0.0).is_none());
        let scene = vec![128; 64];
        let outside = Rect { x: 100.0, y: 100.0, width: 10.0, height: 10.0 };
        let zone = preprocess(&scene, 4, 4, 1.0, outside, 0.0).unwrap();
        assert_eq!(zone.sample_rgba, scene);
        assert!(zone.overlay_bgra.iter().all(|v| *v == 0));
    }
}
