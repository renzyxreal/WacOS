//! Oráculo CPU e fotografia do material Golden Gate; o host vivo usa a GPU.
use comum::windows::core::*;
use comum::windows::Win32::Foundation::E_FAIL;
use comum::windows::Win32::Graphics::Direct2D::Common::*;
use comum::windows::Win32::Graphics::Direct2D::*;
use comum::{col, rf};
use crate::{central_electron_optics as optics, central_electron_scene as scene, ui};
pub use crate::central_electron_gpu::Native;

pub const WINDOW_PAD: f32 = 200.0;
pub const REFRESH_TIMER: usize = 0x4543;

/// Usa o papel limpo da foto, nunca os pixels dos controles já desenhados.
/// As mesmas equações de material são usadas no compositor ao vivo.
pub fn photo(dc: &ID2D1DeviceContext, origin: (f32,f32), dpr: f32,
    surfaces: &[optics::Surface], group: scene::Rect, dark: bool, amount: f32) -> bool {
    let Some(foto) = ui::foto() else { return false };
    let (mut fw,mut fh)=(0,0);
    if unsafe { foto.bmp.GetSize(&mut fw,&mut fh) }.is_err() { return false; }
    let Some(img)=ui::load_photo(&crate::menubar::papel_de_parede(),3840) else { return false };
    let pad=WINDOW_PAD*dpr;
    let left=(origin.0-pad).floor().max(0.0) as u32;
    let top=(origin.1-pad).floor().max(0.0) as u32;
    let right=(origin.0+(group.width+WINDOW_PAD)*dpr).ceil().min(fw as f32) as u32;
    let bottom=(origin.1+(group.height+WINDOW_PAD)*dpr).ceil().min(fh as f32) as u32;
    if right<=left || bottom<=top { return false }
    let (w,h)=(right-left,bottom-top);
    let fit=(fw as f32/img.w as f32).max(fh as f32/img.h as f32);
    let (ox,oy)=((fw as f32-img.w as f32*fit)*0.5,(fh as f32-img.h as f32*fit)*0.5);
    let mut pixels=vec![0u8;w as usize*h as usize*4];
    for y in 0..h { for x in 0..w {
        let sx=(((left+x) as f32+0.5-ox)/fit).floor().clamp(0.0,img.w as f32-1.0) as usize;
        let sy=(((top+y) as f32+0.5-oy)/fit).floor().clamp(0.0,img.h as f32-1.0) as usize;
        let src=(sy*img.w as usize+sx)*4; let dst=(y as usize*w as usize+x as usize)*4;
        pixels[dst..dst+4].copy_from_slice(&[img.px[src+2],img.px[src+1],img.px[src],255]);
    }}
    let (dx,dy)=((origin.0-left as f32)/dpr,(origin.1-top as f32)/dpr);
    let shifted=surfaces.iter().map(|s|optics::Surface{x:s.x+dx,y:s.y+dy,..*s}).collect::<Vec<_>>();
    let group=scene::Rect{x:group.x+dx,y:group.y+dy,..group};
    if crate::foto::central_gpu() {
        let result=(||->Result<bool>{
            let device=comum::gpu::criar_na_tela().ok_or(Error::from(E_FAIL))?;
            let mut renderer=crate::central_electron_gpu::Renderer::new(device)?;
            let output=renderer.fixture(&pixels,w,h,dpr,&shifted,group,dark,amount)?;
            let rt=dc.cast::<ID2D1RenderTarget>()?;
            let bmp=ui::bitmap(&rt,w,h,&output).ok_or(Error::from(E_FAIL))?;
            unsafe{dc.DrawBitmap(&bmp,Some(&rf(-dx,-dy,-dx+w as f32/dpr,-dy+h as f32/dpr)),1.0,D2D1_INTERPOLATION_MODE_LINEAR,None,None);}Ok(true)
        })();
        return match result{Ok(value)=>value,Err(error)=>{eprintln!("central GPU: foto {error:?}");false}};
    }
    let Some(zone)=scene::preprocess(&pixels,w,h,dpr,group,0.0) else {return false};
    let prepared=optics::prepare(w,h,&shifted,dpr);
    let layers=optics::render_prepared_with_options(&zone.sample_rgba,w,h,&prepared,optics::Options{dark,amount});
    unsafe {
        let Ok(rt)=dc.cast::<ID2D1RenderTarget>() else{return false};
        let offset=rf(-dx,-dy,-dx+w as f32/dpr,-dy+h as f32/dpr);
        if let Some(bmp)=ui::bitmap(&rt,w,h,&zone.overlay_bgra) {
            dc.DrawBitmap(&bmp,Some(&offset),1.0,D2D1_INTERPOLATION_MODE_LINEAR,None,None);
        }
        draw_group_shadow(dc,scene::Rect{x:group.x-dx,y:group.y-dy,..group});
        for layer in layers {
            let Some(bmp)=ui::bitmap(&rt,layer.width,layer.height,&layer.pixels) else{return false};
            let (x,y)=(layer.x as f32/dpr-dx,layer.y as f32/dpr-dy);
            dc.DrawBitmap(&bmp,Some(&rf(x,y,x+layer.width as f32/dpr,y+layer.height as f32/dpr)),1.0,D2D1_INTERPOLATION_MODE_LINEAR,None,None);
        }
    }
    true
}

/// CSS group-shadow port, resolved by the native GPU Gaussian instead of an
/// invented stroke stack. It is one group shadow, not a shadow on every control.
unsafe fn draw_group_shadow(dc:&ID2D1DeviceContext, group:scene::Rect) {
    let r=scene::group_shadow_rect(group);
    let Ok(rt)=dc.cast::<ID2D1RenderTarget>() else{return};
    let Ok(target)=rt.CreateCompatibleRenderTarget(None,Some(&D2D_SIZE_U{
        width:(r.width+2.0*WINDOW_PAD).ceil() as u32,
        height:(r.height+2.0*WINDOW_PAD).ceil() as u32}),None,D2D1_COMPATIBLE_RENDER_TARGET_OPTIONS_NONE) else{return};
    target.BeginDraw();target.Clear(Some(&col(0.0,0.0,0.0,0.0)));
    if let Ok(brush)=target.CreateSolidColorBrush(&col(0.0,0.0,0.0,scene::SHADOW_OPACITY),None) {
        target.FillRoundedRectangle(&comum::rr(rf(WINDOW_PAD,WINDOW_PAD,WINDOW_PAD+r.width,WINDOW_PAD+r.height),scene::SHADOW_RADIUS,scene::SHADOW_RADIUS),&brush);
    }
    if target.EndDraw(None,None).is_err(){return;}
    let Ok(bitmap)=target.GetBitmap() else{return};
    let Ok(blur)=dc.CreateEffect(&CLSID_D2D1GaussianBlur) else{return};
    blur.SetInput(0,&bitmap,true);
    let _=blur.SetValue(D2D1_GAUSSIANBLUR_PROP_STANDARD_DEVIATION.0 as u32,D2D1_PROPERTY_TYPE_FLOAT,&scene::SHADOW_SIGMA.to_le_bytes());
    if let Ok(image)=blur.GetOutput(){dc.DrawImage(&image,Some(&comum::pt(r.x-WINDOW_PAD,r.y-WINDOW_PAD)),None,D2D1_INTERPOLATION_MODE_LINEAR,D2D1_COMPOSITE_MODE_SOURCE_OVER);}
}
