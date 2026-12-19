//! Native content primitives ported from Search/companions/dock's Electron Control Centre,
//! refined against references/menubar/golden-gate-control-center.png.
//! Source: golden-gate-theme.js, menubar.css and golden-gate-icons.js. This module
//! owns appearance only: device actions, focus, persisted layout and hit dispatch stay in central.rs.
use std::collections::HashMap;
use std::mem::ManuallyDrop;
use comum::windows::core::*;
use comum::windows::Foundation::Numerics::Matrix3x2;
use comum::windows::Win32::Graphics::Direct2D::Common::*;
use comum::windows::Win32::Graphics::Direct2D::*;
use comum::windows::Win32::Graphics::DirectWrite::*;
use comum::windows::Win32::UI::Shell::SHCreateMemStream;
use comum::{col, mat, pt, rf, rr, Cor, RectF};
use crate::ui;

pub const WIDTH: f32 = 292.0;
pub const CELL: f32 = 64.0;
pub const GAP: f32 = 12.0;
pub const MEDIA_RADIUS: f32 = 44.0;
pub const MEDIA_CORNER_POWER: f32 = 2.95;
pub const WIDE_RADIUS: f32 = 26.0;
pub const WIDE_CORNER_POWER: f32 = 2.15;
pub const CAPTION_SIZE: f32 = 12.2;
pub const DETAIL_SIZE: f32 = 11.0;
pub const SOUND_LABEL_SIZE: f32 = 12.2;
pub const FONT_OPTICAL_SIZE: f32 = 20.0;
pub const THUMB_WIDTH: f32 = 18.0;
pub const THUMB_HEIGHT: f32 = 14.0;
pub const TRACK_HEIGHT: f32 = 4.0;
pub const DETAIL_ALPHA: f32 = 201.0 / 255.0; // .cc-caption small #ffffffc9
pub const GROUP_SHADOW: [f32; 5] = [0.0992, 49.0, 36.0, 46.5, 200.0];
pub const ZONE_BLUR: [f32; 3] = [2.7, 40.0, 20.0];

#[derive(Clone)]
pub struct Formats {
    pub caption: IDWriteTextFormat,
    pub focus: IDWriteTextFormat,
    pub detail: IDWriteTextFormat,
    pub media: IDWriteTextFormat,
    pub artist: IDWriteTextFormat,
    pub bar: IDWriteTextFormat,
}

/// CSS selects the installed variable SF Pro face, not SF Pro Text. DWrite's
/// axes preserve Electron's explicit opsz/wdth settings instead of automatic optical sizing.
pub fn format(size: f32, weight: f32) -> IDWriteTextFormat {
    let family = if comum::app2d::has_font("SF Pro") { "SF Pro".to_string() } else { ui::family() };
    let f = ui::format_face(&family, size, DWRITE_FONT_WEIGHT(weight.round() as i32));
    unsafe {
        let _ = f.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER);
        let _ = comum::cjk::quebrar(&f, DWRITE_WORD_WRAPPING_NO_WRAP);
        if let Ok(variable) = f.cast::<IDWriteTextFormat3>() {
            let _ = variable.SetAutomaticFontAxes(DWRITE_AUTOMATIC_FONT_AXES_NONE);
            let _ = variable.SetFontAxisValues(&[
                DWRITE_FONT_AXIS_VALUE { axisTag: DWRITE_FONT_AXIS_TAG_OPTICAL_SIZE, value: FONT_OPTICAL_SIZE },
                DWRITE_FONT_AXIS_VALUE { axisTag: DWRITE_FONT_AXIS_TAG_WIDTH, value: 100.0 },
                DWRITE_FONT_AXIS_VALUE { axisTag: DWRITE_FONT_AXIS_TAG_WEIGHT, value: weight },
            ]);
        }
        let trim = DWRITE_TRIMMING { granularity: DWRITE_TRIMMING_GRANULARITY_CHARACTER, ..Default::default() };
        if let Ok(ellipsis) = ui::dw().CreateEllipsisTrimmingSign(&f) { let _ = f.SetTrimming(&trim, &ellipsis); }
    }
    f
}

pub fn formats() -> Formats {
    FORMATS.with(|cached| cached.get_or_init(|| Formats {
        caption: format(CAPTION_SIZE, 625.0), focus: format(CAPTION_SIZE, 650.0), detail: format(DETAIL_SIZE, 400.0),
        media: format(12.2, 600.0), artist: format(10.0, 400.0), bar: format(SOUND_LABEL_SIZE, 650.0),
    }).clone())
}
thread_local! { static FORMATS: std::cell::OnceCell<Formats> = const { std::cell::OnceCell::new() }; }

#[derive(Clone, Copy)]
pub struct CapsuleContent { pub symbol: RectF, pub glyph: RectF, pub caption: RectF, pub detail: RectF, pub single: RectF }
pub fn capsule_content(r: RectF) -> CapsuleContent {
    let cy = (r.top + r.bottom) * 0.5;
    // CSS: padding 12px 14px; symbol 36; gap7; line-height15; small margin-top2.
    CapsuleContent { symbol: rf(r.left + 14.0, cy - 18.0, r.left + 50.0, cy + 18.0),
        glyph: rf(r.left + 20.0, cy - 12.0, r.left + 44.0, cy + 12.0),
        caption: rf(r.left + 57.0, cy - 16.0, r.right - 14.0, cy - 1.0),
        detail: rf(r.left + 57.0, cy + 1.0, (r.left + 127.0).min(r.right - 14.0), cy + 16.0),
        single: rf(r.left + 57.0, cy - 7.5, r.right - 14.0, cy + 7.5) }
}

#[derive(Clone, Copy)]
pub struct MediaContent { pub artwork: RectF, pub title: RectF, pub artist: RectF, pub previous: RectF, pub play: RectF, pub next: RectF }
pub fn media_content(r: RectF, has_artist: bool) -> MediaContent {
    let cy = r.bottom - 30.0;
    MediaContent { artwork: rf(r.left + 14.0, r.top + 14.0, r.left + 54.0, r.top + 54.0),
        title: rf(r.left + if has_artist {15.0} else {14.0}, r.top + if has_artist { 64.0 } else { 71.5 }, r.right - 15.0, r.top + if has_artist { 80.0 } else { 87.5 }),
        artist: rf(r.left + 15.0, r.top + 81.0, r.right - 15.0, r.top + 94.0),
        previous: rf(r.left + 16.0, cy - 12.0, r.left + 40.0, cy + 12.0),
        play: rf((r.left+r.right)*0.5 - 10.5, cy - 10.5, (r.left+r.right)*0.5 + 10.5, cy + 10.5),
        next: rf(r.right - 40.0, cy - 12.0, r.right - 16.0, cy + 12.0) }
}

#[derive(Clone, Copy)]
pub struct SliderMetrics { pub label: RectF, pub track: RectF, pub track_hit: RectF, pub low_icon: RectF, pub high_icon: RectF, pub output: RectF, pub output_icon: RectF }
pub fn slider_metrics(r: RectF, output: bool) -> SliderMetrics {
    let cy = r.top + 42.0; // top10.5 + heading16 + gap2.5 + row26/2
    let (left, right) = (r.left + 16.0, r.right - 14.0);
    let (track_left, track_right) = if output { (left + 18.0, right - 64.0) } else { (left + 21.0, right - 23.5) };
    let low_size = if output {15.0} else {16.0};
    let low_cx = left + if output { 6.0 } else { 7.0 };
    let low_cy = cy + if output {0.0} else {0.5};
    let high_size = if output { 23.0 } else { 17.0 };
    let high_x = if output { right - 58.0 } else { right - 17.5 };
    let out = rf(right - 26.0, cy - 13.0, right, cy + 13.0);
    SliderMetrics { label: rf(left, r.top + 10.5, right, r.top + 26.5),
        track: rf(track_left, cy - 2.0, track_right, cy + 2.0),
        track_hit: rf(track_left - THUMB_WIDTH*0.5, cy - 13.0, track_right + THUMB_WIDTH*0.5, cy + 13.0),
        low_icon: rf(low_cx-low_size*0.5, low_cy-low_size*0.5, low_cx+low_size*0.5, low_cy+low_size*0.5),
        high_icon: rf(high_x-1.0, cy-high_size*0.5+0.5, high_x+high_size-1.0, cy+high_size*0.5+0.5),
        output: out, output_icon: rf(out.left+5.5, out.top+5.5, out.right-5.5, out.bottom-5.5) }
}

pub unsafe fn draw_media_placeholder(dc: &ID2D1DeviceContext, brush: &ID2D1SolidColorBrush, r: RectF) {
    brush.SetColor(&col(1.0,1.0,1.0,32.0/255.0));
    dc.FillRoundedRectangle(&rr(r,10.0,10.0),brush);
}

pub unsafe fn draw_track(dc: &ID2D1DeviceContext, brush: &ID2D1SolidColorBrush, track: RectF, value: f32, visible: f32, _pressed: f32) {
    let value=value.clamp(0.0,1.0);
    let x=track.left+(track.right-track.left)*value;
    brush.SetColor(&col(1.0,1.0,1.0,68.0/255.0));
    dc.FillRoundedRectangle(&rr(track,2.0,2.0),brush);
    if x>track.left { brush.SetColor(&col(1.0,1.0,1.0,1.0)); dc.FillRoundedRectangle(&rr(rf(track.left,track.top,x,track.bottom),2.0,2.0),brush); }
    if visible>0.001 {
        let t=visible.clamp(0.0,1.0);
        let w=THUMB_WIDTH*(0.67+0.33*t); let h=THUMB_HEIGHT*(0.286+0.714*t);
        let cy=(track.top+track.bottom)*0.5;
        let thumb=rr(rf(x-w*0.5,cy-h*0.5,x+w*0.5,cy+h*0.5),h*0.5,h*0.5);
        let gradient=THUMB_GRADIENT.with(|cached| {
            let mut cached=cached.borrow_mut();
            if cached.as_ref().map(|(target,_)|target!=dc).unwrap_or(true) {
                let target=dc.cast::<ID2D1RenderTarget>().ok()?;
                let stops=[D2D1_GRADIENT_STOP{position:0.0,color:col(245.0/255.0,244.0/255.0,245.0/255.0,1.0)},
                    D2D1_GRADIENT_STOP{position:1.0,color:col(238.0/255.0,237.0/255.0,239.0/255.0,1.0)}];
                let collection=target.CreateGradientStopCollection(&stops,D2D1_GAMMA_2_2,D2D1_EXTEND_MODE_CLAMP).ok()?;
                let gradient=dc.CreateLinearGradientBrush(&D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES{startPoint:pt(0.0,0.0),endPoint:pt(1.0,0.0)},None,&collection).ok()?;
                *cached=Some((dc.clone(),gradient));
            }
            cached.as_ref().map(|(_,brush)|brush.clone())
        });
        if let Some(gradient)=gradient {
            // CSS linear-gradient(100deg): 0deg points up, clockwise positive.
            let angle=100.0_f32.to_radians(); let (dx,dy)=(angle.sin(),-angle.cos());
            let half=(w*dx.abs()+h*dy.abs())*0.5;
            gradient.SetStartPoint(pt(x-dx*half,cy-dy*half)); gradient.SetEndPoint(pt(x+dx*half,cy+dy*half));
            gradient.SetOpacity(t); dc.FillRoundedRectangle(&thumb,&gradient);
        } else {
            brush.SetColor(&col(245.0/255.0,244.0/255.0,245.0/255.0,t));
            dc.FillRoundedRectangle(&thumb,brush);
        }
    }
}

// Os caches com objetos do D2D ficam em ManuallyDrop: o destrutor de um thread_local roda dentro do ExitProcess, quando
// soltar a última referência do dispositivo derruba o processo (0xC000000D no ntdll). As trocas em uso soltam normalmente.
thread_local! { static THUMB_GRADIENT: ManuallyDrop<std::cell::RefCell<Option<(ID2D1DeviceContext,ID2D1LinearGradientBrush)>>> = const { ManuallyDrop::new(std::cell::RefCell::new(None)) }; }

struct IconCache { target: ID2D1DeviceContext5, documents: HashMap<(String,u32),ID2D1SvgDocument> }
thread_local! { static ICONS: ManuallyDrop<std::cell::RefCell<Option<IconCache>>> = const { ManuallyDrop::new(std::cell::RefCell::new(None)) }; }

// Arquivos opcionais escolhidos pelo usuário, somente neste processo.
// Sem eles, a Central usa os símbolos do WacOS, nos mesmos tamanhos da Central sem a refração.
thread_local! {
    static LOCAL_ICONS:std::cell::RefCell<HashMap<String,Option<String>>>=std::cell::RefCell::new(HashMap::new());
}
/// O nome pedido e depois os outros nomes do mesmo desenho, para uma pasta local com qualquer um deles.
fn local_names(name:&str)->impl Iterator<Item=&str> {
    let others:&'static [&'static str]=match name {
        "backward.fill"=>&["previous"],"forward.fill"=>&["next"],
        "play.fill"=>&["play"],"pause.fill"=>&["pause"],
        "speaker.fill"|"speaker.slash.fill"=>&["speaker"],"speaker.wave.3.fill"=>&["sound"],
        "airplay.audio"|"airplayaudio"=>&["output"],
        "circle.lefthalf.filled"=>&["appearance"],"circle.lefthalf.filled.active"=>&["appearance.active"],
        "dot.radiowaves.left.and.right"=>&["proprio.airdrop","sharing"],
        "proprio.bluetooth"=>&["bluetooth"],"moon.fill"=>&["focus"],
        _=>&[],
    };
    std::iter::once(name).chain(others.iter().copied())
}
fn local_icon_source(name:&str)->Option<String> {
    if !name.chars().all(|c|c.is_ascii_alphanumeric() || c=='.' || c=='_'){return None;}
    LOCAL_ICONS.with(|cache|cache.borrow_mut().entry(name.to_string()).or_insert_with(||{
        let dir=std::path::PathBuf::from(std::env::var_os("WACOS_CC_SYMBOLS_DIR")?);
        local_names(name).find_map(|name|std::fs::read_to_string(dir.join(format!("{name}.svg"))).ok())
    }).clone())
}
/// Há um desenho (SVG ou PNG) para este símbolo em WACOS_CC_SYMBOLS_DIR.
pub fn has_local_icon(name:&str)->bool {
    let Some(dir)=std::env::var_os("WACOS_CC_SYMBOLS_DIR") else{return false;};
    if !name.chars().all(|c|c.is_ascii_alphanumeric() || c=='.' || c=='_'){return false;}
    let dir=std::path::PathBuf::from(dir);
    local_icon_source(name).is_some() || local_names(name).any(|n|dir.join(format!("{n}.png")).is_file())
}
// Alguns símbolos do sistema não fazem parte da fonte pública. A imagem
// original pode ser fornecida localmente; só seu alfa vira máscara de tinta.
struct RasterIconCache {
    target:ID2D1DeviceContext,
    bitmaps:HashMap<(String,u32),Option<(ID2D1Bitmap,u32,u32)>>,
}
thread_local! {
    static LOCAL_RASTERS:ManuallyDrop<std::cell::RefCell<Option<RasterIconCache>>>=const {ManuallyDrop::new(std::cell::RefCell::new(None))};
}
unsafe fn draw_local_raster(dc:&ID2D1DeviceContext,name:&str,r:RectF,color:Cor)->bool {
    let Some(dir)=std::env::var_os("WACOS_CC_SYMBOLS_DIR") else{return false;};
    if !name.chars().all(|c|c.is_ascii_alphanumeric() || c=='.' || c=='_'){return false;}
    let byte=|v:f32|(v.clamp(0.0,1.0)*255.0).round() as u32;
    let rgba=(byte(color.r)<<24)|(byte(color.g)<<16)|(byte(color.b)<<8)|byte(color.a);
    LOCAL_RASTERS.with(|cache|{
        let mut cache=cache.borrow_mut();
        if cache.as_ref().is_none_or(|cache|cache.target!=*dc) {
            *cache=Some(RasterIconCache{target:dc.clone(),bitmaps:HashMap::new()});
        }
        let cache=cache.as_mut().unwrap();
        if cache.bitmaps.len()>=128 {cache.bitmaps.clear();}
        let bitmap=cache.bitmaps.entry((name.to_string(),rgba)).or_insert_with(||{
            let dir=std::path::Path::new(&dir);
            let file=local_names(name).map(|name|dir.join(format!("{name}.png"))).find(|file|file.is_file())?;
            let mut img=ui::load_photo(file.to_str()?,512)?;
            for pixel in img.px.chunks_exact_mut(4) {
                let alpha=pixel[3] as f32/255.0*color.a.clamp(0.0,1.0);
                pixel.copy_from_slice(&[(color.b.clamp(0.0,1.0)*alpha*255.0).round() as u8,
                    (color.g.clamp(0.0,1.0)*alpha*255.0).round() as u8,
                    (color.r.clamp(0.0,1.0)*alpha*255.0).round() as u8,(alpha*255.0).round() as u8]);
            }
            let props=D2D1_BITMAP_PROPERTIES{pixelFormat:D2D1_PIXEL_FORMAT{
                format:comum::windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM,
                alphaMode:D2D1_ALPHA_MODE_PREMULTIPLIED},dpiX:96.0,dpiY:96.0};
            let target:ID2D1RenderTarget=dc.cast().ok()?;
            let bitmap=target.CreateBitmap(D2D_SIZE_U{width:img.w,height:img.h},
                Some(img.px.as_ptr().cast()),img.w*4,&props).ok()?;
            Some((bitmap,img.w,img.h))
        });
        let Some((bitmap,w,h))=bitmap else{return false;};
        let k=((r.right-r.left)/(*w as f32)).min((r.bottom-r.top)/(*h as f32))/1.17;
        if !k.is_finite() || k<=0.0{return false;}
        let (w,h)=(*w as f32*k,*h as f32*k);
        let (cx,cy)=((r.left+r.right)*0.5,(r.top+r.bottom)*0.5);
        dc.DrawBitmap(&*bitmap,Some(&rf(cx-w*0.5,cy-h*0.5,cx+w*0.5,cy+h*0.5)),1.0,D2D1_INTERPOLATION_MODE_LINEAR,None,None);
        true
    })
}
/// Desenha o símbolo da pasta local; false = não há um, e quem chamou usa o símbolo do WacOS.
pub unsafe fn draw_icon(dc: &ID2D1DeviceContext, name: &str, r: RectF, color: Cor) -> bool {
    if draw_local_raster(dc,name,r,color){return true;}
    let Some(svg)=local_icon_source(name) else {return false};
    let width=24.0_f32;
    let Ok(target)=dc.cast::<ID2D1DeviceContext5>() else { return false };
    let byte=|v:f32| (v.clamp(0.0,1.0)*255.0).round() as u32;
    let rgba=(byte(color.r)<<24)|(byte(color.g)<<16)|(byte(color.b)<<8)|byte(color.a);
    let doc=ICONS.with(|cache| {
        let mut cache=cache.borrow_mut();
        if cache.as_ref().map(|c|c.target!=target).unwrap_or(true) { *cache=Some(IconCache {target:target.clone(),documents:HashMap::new()}); }
        let cache=cache.as_mut()?; let key=(name.to_string(),rgba);
        if let Some(document)=cache.documents.get(&key) { return Some(document.clone()) }
        let ink=format!("#{:06x}",rgba>>8);
        let xml=svg.replace("currentColor",&ink)
            .replace("<svg ",&format!("<svg opacity=\"{}\" ",color.a.clamp(0.0,1.0)));
        let stream=SHCreateMemStream(Some(xml.as_bytes()))?;
        let document=target.CreateSvgDocument(&stream,D2D_SIZE_F{width,height:24.0}).ok()?;
        if cache.documents.len()>=128 { cache.documents.clear(); }
        cache.documents.insert(key,document.clone()); Some(document)
    });
    let Some(doc)=doc else { return false };
    let k=((r.right-r.left)/width).min((r.bottom-r.top)/24.0);
    if !k.is_finite()||k<=0.0 { return false }
    let mut old=Matrix3x2::default(); dc.GetTransform(&mut old);
    let local=Matrix3x2{M11:k,M12:0.0,M21:0.0,M22:k,M31:(r.left+r.right-width*k)*0.5,M32:(r.top+r.bottom-24.0*k)*0.5};
    dc.SetTransform(&mat::mul(&local,&old)); target.DrawSvgDocument(&doc); dc.SetTransform(&old); true
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test] fn source_grid_and_content_metrics() {
        assert_eq!(WIDTH,4.0*CELL+3.0*GAP);
        let c=capsule_content(rf(8.0,8.0,148.0,72.0));
        assert_eq!(c.symbol.right-c.symbol.left,36.0);
        assert_eq!(c.caption.left-c.symbol.right,7.0);
        let m=media_content(rf(0.0,0.0,140.0,140.0),false);
        assert_eq!(m.artwork.right-m.artwork.left,40.0);
        assert_eq!(m.title.top,71.5);
        assert_eq!(m.play.bottom-m.play.top,21.0);
    }
    #[test] fn local_symbols_accept_the_other_names_of_the_same_drawing() {
        assert_eq!(local_names("forward.fill").collect::<Vec<_>>(),["forward.fill","next"]);
        assert_eq!(local_names("wifi").collect::<Vec<_>>(),["wifi"]);
        // um riscado nunca cai no desenho ligado
        assert_eq!(local_names("bluetooth.slash").collect::<Vec<_>>(),["bluetooth.slash"]);
        assert_eq!(local_names("airdrop.slash").collect::<Vec<_>>(),["airdrop.slash"]);
    }
    #[test] fn device_caches_have_no_destructor_at_exit() {
        fn drops<T>(_:&'static std::thread::LocalKey<T>)->bool {std::mem::needs_drop::<T>()}
        assert!(!drops(&ICONS) && !drops(&LOCAL_RASTERS) && !drops(&THUMB_GRADIENT));
    }
    #[test] fn source_slider_metrics_and_icons() {
        let s=slider_metrics(rf(0.0,0.0,292.0,64.0),true);
        assert_eq!((s.track.top+s.track.bottom)*0.5,42.0);
        assert_eq!(s.track.right-s.track.left,180.0);
        assert_eq!(s.output.right-s.output.left,26.0);
        assert_eq!(s.track_hit.right-s.track.right,THUMB_WIDTH*0.5);
    }
}
