//! Native Golden Gate module material. The backdrop supplies the actual blurred desktop;
//! this renderer adds only translucent lighting, a silhouette-matched rim and an outside shadow.
//! Keep one `Renderer` per panel. Steady frames reuse device brushes and local geometry.

use comum::windows::core::*;
use comum::windows::Foundation::Numerics::Matrix3x2;
use comum::windows::Win32::Graphics::Direct2D::Common::*;
use comum::windows::Win32::Graphics::Direct2D::*;
use comum::{col, mat, pt, rf, rr, Cor, RectF};

use crate::{ui, vidro};

const CACHE_LIMIT: usize = 96;

#[derive(Clone, Copy, PartialEq, Eq)]
struct ShapeKey {
    width: u32,
    height: u32,
    radius: u32,
    scale: u32,
    continuous: bool,
}

impl ShapeKey {
    fn new(r: RectF, radius: f32, continuous: bool, scale: f32) -> Option<Self> {
        let (width, height) = (r.right - r.left, r.bottom - r.top);
        if ![r.left, r.top, r.right, r.bottom, radius, scale].iter().all(|v| v.is_finite())
            || width < 2.0 || height < 2.0 || scale <= 0.0 {
            return None;
        }
        let radius = radius.clamp(0.0, width.min(height) * 0.5);
        Some(Self { width: width.to_bits(), height: height.to_bits(), radius: radius.to_bits(),
            scale: scale.clamp(0.5, 8.0).to_bits(), continuous })
    }
}

struct Shape {
    key: ShapeKey,
    used: u64,
    face: ID2D1Geometry,
    inset: ID2D1Geometry,
    shadow: ID2D1Geometry,
    outside: ID2D1Geometry,
}

/// Continuous corners for cards; exact circular arcs for circles and capsules.
pub unsafe fn geometry(factory: &ID2D1Factory, r: RectF, radius: f32, continuous: bool) -> Option<ID2D1Geometry> {
    if continuous {
        vidro::squircle(factory, r, radius).map(Into::into)
    } else {
        factory.CreateRoundedRectangleGeometry(&rr(r, radius, radius)).ok().map(Into::into)
    }
}

impl Shape {
    unsafe fn new(key: ShapeKey, used: u64) -> Option<Self> {
        let (width, height, radius, scale) = (f32::from_bits(key.width), f32::from_bits(key.height),
            f32::from_bits(key.radius), f32::from_bits(key.scale));
        let factory = ui::d2d();
        let face = geometry(factory, rf(0.0, 0.0, width, height), radius, key.continuous)?;
        let px = 1.0 / scale;
        let inset_by = px.min(width * 0.2).min(height * 0.2);
        let inset = geometry(factory, rf(inset_by, inset_by, width - inset_by, height - inset_by),
            (radius - inset_by).max(0.0), key.continuous)?;
        let shadow: ID2D1Geometry = factory.CreateTransformedGeometry(&face, &mat::trans(0.0, 1.5)).ok()?.into();
        // Clip the soft strokes outside the original face, so they cannot dirty the captured desktop inside it.
        let bounds: ID2D1Geometry = factory.CreateRectangleGeometry(&rf(-14.0, -14.0, width + 14.0, height + 14.0)).ok()?.into();
        let outside = factory.CreatePathGeometry().ok()?;
        let sink = outside.Open().ok()?;
        bounds.CombineWithGeometry(&face, D2D1_COMBINE_MODE_EXCLUDE, None, 0.15, &sink).ok()?;
        sink.Close().ok()?;
        Some(Self { key, used, face, inset, shadow, outside: outside.into() })
    }
}

struct Brushes {
    target: ID2D1DeviceContext,
    solid: ID2D1SolidColorBrush,
    surface: ID2D1LinearGradientBrush,
    light: ID2D1LinearGradientBrush,
    reflection: ID2D1LinearGradientBrush,
}

unsafe fn gradient(dc: &ID2D1DeviceContext, stops: &[(f32, Cor)]) -> Option<ID2D1LinearGradientBrush> {
    let stops: Vec<_> = stops.iter().map(|(position, color)| D2D1_GRADIENT_STOP { position: *position, color: *color }).collect();
    let target: ID2D1RenderTarget = dc.cast().ok()?;
    let collection = target.CreateGradientStopCollection(&stops, D2D1_GAMMA_2_2, D2D1_EXTEND_MODE_CLAMP).ok()?;
    dc.CreateLinearGradientBrush(&D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES {
        startPoint: pt(0.0, 0.0), endPoint: pt(0.0, 1.0),
    }, None, &collection).ok()
}

impl Brushes {
    unsafe fn new(dc: &ID2D1DeviceContext) -> Option<Self> {
        let solid = dc.CreateSolidColorBrush(&col(0.0, 0.0, 0.0, 1.0), None).ok()?;
        // All stops are translucent. No image, noise texture or substitute for desktop blur is drawn here.
        let surface = gradient(dc, &[
            (0.0, col(1.0, 1.0, 1.0, 0.16)),
            (0.38, col(1.0, 1.0, 1.0, 0.025)),
            (0.72, col(1.0, 1.0, 1.0, 0.008)),
            (1.0, col(0.0, 0.0, 0.0, 0.075)),
        ])?;
        let specular = [
            (0.0, col(1.0, 1.0, 1.0, 1.0)),
            (0.18, col(1.0, 1.0, 1.0, 0.76)),
            (0.52, col(1.0, 1.0, 1.0, 0.08)),
            (1.0, col(1.0, 1.0, 1.0, 0.0)),
        ];
        let light = gradient(dc, &specular)?;
        let reflection = gradient(dc, &[
            (0.0, col(1.0, 1.0, 1.0, 0.58)),
            (0.42, col(1.0, 1.0, 1.0, 0.18)),
            (1.0, col(1.0, 1.0, 1.0, 0.0)),
        ])?;
        Some(Self { target: dc.clone(), solid, surface, light, reflection })
    }
}

/// Unit vector pointing from the light toward the centre. Centre/absent pointers use the same stable key light.
fn light_direction(width: f32, height: f32, lx: f32, ly: f32) -> (f32, f32) {
    if lx.is_finite() && ly.is_finite() && lx >= 0.0 && ly >= 0.0 {
        let (x, y) = ((0.5 - lx.clamp(0.0, 1.0)) * width, (0.5 - ly.clamp(0.0, 1.0)) * height);
        let length = x.hypot(y);
        if length > 0.5 { return (x / length, y / length); }
    }
    (std::f32::consts::FRAC_1_SQRT_2, std::f32::consts::FRAC_1_SQRT_2)
}

#[derive(Default)]
pub struct Renderer {
    brushes: Option<Brushes>,
    shapes: Vec<Shape>,
    clock: u64,
}

impl Renderer {
    /// Draw native lighting over an existing real backdrop. `lx/ly` are normalized pointer coordinates,
    /// or negative when absent. The renderer restores the caller's transform and does not change blend mode.
    /// Returns false if invalid input or resource creation prevents drawing; callers may use their fallback.
    #[allow(clippy::too_many_arguments)]
    pub unsafe fn draw(&mut self, dc: &ID2D1DeviceContext, r: RectF, radius: f32, continuous: bool,
        dark: bool, hover: bool, pressed: bool, lx: f32, ly: f32, scale: f32) -> bool {
        let Some(key) = ShapeKey::new(r, radius, continuous, scale) else { return false };
        if self.brushes.as_ref().map(|b| &b.target != dc).unwrap_or(true) {
            // A recreated device/photo context cannot use the old device-dependent brushes.
            self.brushes = Brushes::new(dc);
            self.shapes.clear();
        }
        if self.brushes.is_none() { return false; }
        self.clock = self.clock.wrapping_add(1);
        let index = if let Some(index) = self.shapes.iter().position(|s| s.key == key) {
            index
        } else {
            let Some(shape) = Shape::new(key, self.clock) else { return false };
            if self.shapes.len() == CACHE_LIMIT {
                let oldest = self.shapes.iter().enumerate().min_by_key(|(_, s)| s.used).map(|(i, _)| i).unwrap_or(0);
                self.shapes[oldest] = shape;
                oldest
            } else {
                self.shapes.push(shape);
                self.shapes.len() - 1
            }
        };
        self.shapes[index].used = self.clock;
        let shape = &self.shapes[index];
        let brushes = self.brushes.as_ref().unwrap();
        let (width, height, scale) = (f32::from_bits(key.width), f32::from_bits(key.height), f32::from_bits(key.scale));
        let px = 1.0 / scale;
        let mut old = Matrix3x2::default();
        dc.GetTransform(&mut old);
        dc.SetTransform(&mat::mul(&mat::trans(r.left, r.top), &old));

        let mut outside = D2D1_LAYER_PARAMETERS1 {
            contentBounds: rf(-14.0, -14.0, width + 14.0, height + 14.0),
            geometricMask: std::mem::ManuallyDrop::new(Some(shape.outside.clone())),
            maskAntialiasMode: D2D1_ANTIALIAS_MODE_PER_PRIMITIVE, maskTransform: mat::ident(),
            opacity: 1.0, opacityBrush: std::mem::ManuallyDrop::new(None), layerOptions: D2D1_LAYER_OPTIONS1_NONE,
        };
        dc.PushLayer(&outside, None);
        // PushLayer retains its own mask; release the temporary COM reference instead of leaking one per module/frame.
        std::mem::ManuallyDrop::drop(&mut outside.geometricMask);
        for (spread, alpha) in [(14.0, 0.006), (11.0, 0.009), (8.0, 0.014), (5.5, 0.022), (3.5, 0.030), (1.8, 0.042)] {
            brushes.solid.SetColor(&col(0.0, 0.0, 0.0, alpha * if dark { 1.25 } else { 1.0 }));
            dc.DrawGeometry(&shape.shadow, &brushes.solid, spread, None);
        }
        dc.PopLayer();

        brushes.surface.SetStartPoint(pt(0.0, 0.0));
        brushes.surface.SetEndPoint(pt(width * 0.18, height));
        brushes.surface.SetOpacity(if pressed { 1.0 } else if hover { 0.88 } else if dark { 0.66 } else { 0.78 });
        dc.FillGeometry(&shape.face, &brushes.surface, None);
        if hover || pressed {
            brushes.solid.SetColor(&col(1.0, 1.0, 1.0, if pressed { 0.065 } else { 0.025 }));
            dc.FillGeometry(&shape.face, &brushes.solid, None);
        }

        let contour = comum::vidro::contorno().clamp(0.0, 2.0);
        if contour > 0.001 {
            // A narrow dark inner edge separates the lens from bright content without a heavy outside outline.
            brushes.solid.SetColor(&col(0.0, 0.0, 0.0, (if dark { 0.21 } else { 0.17 }) * contour));
            dc.DrawGeometry(&shape.inset, &brushes.solid, px, None);
            let (ux, uy) = light_direction(width, height, lx, ly);
            let extent = (width * 0.5 / ux.abs().max(0.001)).min(height * 0.5 / uy.abs().max(0.001));
            let (x, y) = (width * 0.5 - ux * extent, height * 0.5 - uy * extent);
            let span = width.min(height) * 0.8 + width.max(height) * 0.25;
            brushes.light.SetStartPoint(pt(x, y));
            brushes.light.SetEndPoint(pt(x + ux * span, y + uy * span));
            brushes.light.SetOpacity(((if dark { 0.56 } else { 0.72 }) * contour * if pressed { 1.18 } else if hover { 1.08 } else { 1.0 }).min(1.0));
            dc.DrawGeometry(&shape.inset, &brushes.light, px, None);
            // Broad, quieter reflection at the opposing edge provides thickness without a uniform white ring.
            brushes.reflection.SetStartPoint(pt(width - x, height - y));
            brushes.reflection.SetEndPoint(pt(width - x - ux * span * 1.35, height - y - uy * span * 1.35));
            brushes.reflection.SetOpacity((0.34 * contour).min(1.0));
            dc.DrawGeometry(&shape.inset, &brushes.reflection, 1.5 * px, None);
        }
        dc.SetTransform(&old);
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pointer_lighting_tracks_the_correct_edge_without_a_centre_singularity() {
        let right = light_direction(140.0, 64.0, 1.0, 0.5);
        assert_eq!(right, (-1.0, 0.0));
        let bottom = light_direction(140.0, 64.0, 0.5, 1.0);
        assert_eq!(bottom, (0.0, -1.0));
        let fallback = light_direction(140.0, 64.0, -1.0, -1.0);
        assert_eq!(light_direction(140.0, 64.0, 0.5, 0.5), fallback);
        assert_eq!(light_direction(140.0, 64.0, f32::NAN, 1.0), fallback);
    }

    #[test]
    fn shape_keys_keep_dpi_and_corner_family_separate_and_reject_invalid_surfaces() {
        let r = rf(0.0, 0.0, 140.0, 64.0);
        let round = ShapeKey::new(r, 100.0, false, 1.0).unwrap();
        assert_eq!(f32::from_bits(round.radius), 32.0);
        assert!(round != ShapeKey::new(r, 100.0, true, 1.0).unwrap());
        assert!(round != ShapeKey::new(r, 100.0, false, 2.0).unwrap());
        assert!(ShapeKey::new(r, f32::NAN, false, 1.0).is_none());
        assert!(ShapeKey::new(rf(0.0, 0.0, 0.0, 64.0), 12.0, true, 1.0).is_none());
        assert!(ShapeKey::new(r, 12.0, true, 0.0).is_none());
    }
}
