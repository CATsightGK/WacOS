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
pub const SYMBOL_OPTICAL_SIZE: f32 = 17.0;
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

// SVGs derivados de golden-gate-icons.js, com ajustes ópticos medidos na referência.
// Os símbolos da fonte instalada continuam opcionais; não são distribuídos com o app.
fn icon_source(name: &str) -> Option<(&'static str, f32)> {
    Some(match name {
        "wifi" => (r##"<path d="M3.2 7.5C8.4 3.1 15.6 3.1 20.8 7.5M7 12.1a8 8 0 0 1 10 0" fill="none" stroke="currentColor" stroke-width="2.7" stroke-linecap="round"/><path d="M9.5 16.1q2.5-2 5 0q.6.6 0 1.2L12.8 19q-.8.8-1.6 0l-1.7-1.7q-.6-.6 0-1.2Z"/>"##,24.0),
        "bluetooth"|"proprio.bluetooth" => (r##"<path transform="translate(-.75 1.75) scale(1 .875)" d="M8 5.5 17.5 16l-5.5 5V3l5.5 4.5L8 17.5" fill="none" stroke="currentColor" stroke-width="1.9" stroke-linejoin="round" stroke-linecap="round"/>"##,24.0),
        "bluetooth.slash" => (r##"<path d="M13.8825 17.9539L11.4883 19.9115L11.4883 15.5596M11.4883 8.4102V3.9323L16.9170 7.9271L13.8802 10.8021M10.2076 14.2790L7.5401 16.8044M6.1610 6.6577L18.7883 19.2850" fill="none" stroke="currentColor" stroke-width="1.6475" stroke-linecap="round" stroke-linejoin="round"/>"##,24.0),
        "airdrop.slash" => (r##"<path d="M8.1163 4.6419A8.6807 8.6807 0 0 1 19.8360 16.3571M7.7619 19.8237A8.6807 8.6807 0 0 1 4.4447 8.3241M10.1111 6.6360A6.0474 6.0474 0 0 1 17.8412 14.3630M8.9182 17.4453A6.0474 6.0474 0 0 1 6.4420 10.3206M10.0805 15.0560A3.4189 3.4189 0 0 1 8.7383 12.6161M12.3974 8.9213A3.4189 3.4189 0 0 1 15.5549 12.0776M4.2487 4.4521L20.0337 20.2307" fill="none" stroke="currentColor" stroke-width="1.4356" stroke-linecap="round" stroke-linejoin="round"/>"##,24.0),
        "sharing"|"dot.radiowaves.left.and.right" => (r##"<path d="M7.5166 20.1735a8.6744 8.6744 0 1 1 8.7606 0M8.6721 17.7969a6.0430 6.0430 0 1 1 6.4496 0M9.8335 15.4093a3.4165 3.4165 0 1 1 4.1268 0" fill="none" stroke="currentColor" stroke-width="1.4299" stroke-linecap="round"/><circle cx="11.8969" cy="12.6863" r="1.3568"/>"##,24.0),
        "focus"|"moon.fill" => (r##"<path d="M10.7 2.3a9.8 9.8 0 1 0 11 11.8A8.2 8.2 0 0 1 10.7 2.3Z"/>"##,24.0),
        "tasks"|"squares.leading.rectangle"|"rectangle.3.group" => (r##"<rect x="8.6529" y="5.5139" width="15.5905" height="13.8134" rx="1.8797" fill="none" stroke="currentColor" stroke-width="2.0916" opacity=".4983"/><rect x=".85" y="4" width="4" height="4" rx=".8"/><rect x=".85" y="10.5" width="4" height="4" rx=".8"/><rect x=".85" y="17" width="4" height="4" rx=".8"/>"##,26.0),
        "desktop"|"rectangle.on.rectangle" => (r##"<g fill="none" stroke="currentColor" stroke-width="2.2636"><path d="M7.6765 16.7461H4.5496a2.0230 2.0230 0 0 1 -2.0230 -2.0230V4.7092a2.0230 2.0230 0 0 1 2.0230 -2.0230H18.7165a2.0230 2.0230 0 0 1 2.0230 2.0230V7.5472"/><rect x="7.6765" y="7.5472" width="18.2128" height="14.0599" rx="2.0230"/></g>"##,28.0),
        "appearance.active"|"circle.lefthalf.filled.active" => (r##"<path fill-rule="evenodd" d="M12.1806 2.2781a9.9930 9.9930 0 1 1 0 19.9859a9.9930 9.9930 0 1 1 0 -19.9859ZM12.1806 4.4715a7.7995 7.7995 0 0 1 0 15.5991ZM12.1806 8.4416a3.8295 3.8295 0 0 0 0 7.6590Z"/><path d="M12.1806 8.4416a3.8295 3.8295 0 0 1 0 7.6590Z"/>"##,24.0),
        "appearance"|"circle.lefthalf.filled" => (r##"<path fill-rule="evenodd" d="M12.1788 2.2780a9.9930 9.9930 0 1 1 0 19.9859a9.9930 9.9930 0 1 1 0 -19.9859ZM12.1788 4.4712a7.7998 7.7998 0 0 0 0 15.5996ZM12.1788 8.4391a3.8319 3.8319 0 0 1 0 7.6638Z"/><path d="M12.1788 8.4391a3.8319 3.8319 0 0 0 0 7.6638Z"/>"##,24.0),
        "keyboardControl"|"keyboard" => (r##"<g fill="none" stroke="currentColor" stroke-width="2.1555" opacity=".5006"><rect x="1.4688" y="4.3603" width="20.6379" height="15.9257" rx="2.8725"/><path d="M1.4688 7.8508h20.6379" stroke-width="1.6331"/></g><rect x="5" y="14.6" width="13.5" height="3" rx=".7"/>"##,24.0),
        "brightness"|"sun.max" => (r##"<circle cx="12" cy="12" r="5.6"/><g><circle cx="12" cy="1.5" r="1"/><circle cx="19.42" cy="4.58" r="1"/><circle cx="22.5" cy="12" r="1"/><circle cx="19.42" cy="19.42" r="1"/><circle cx="12" cy="22.5" r="1"/><circle cx="4.58" cy="19.42" r="1"/><circle cx="1.5" cy="12" r="1"/><circle cx="4.58" cy="4.58" r="1"/></g>"##,24.0),
        "brightnessHigh" => (r##"<circle cx="11.7516" cy="12.2337" r="5.4403"/><path d="M20.2848 12.2337L22.5726 12.2337M17.7855 18.2676L19.4032 19.8853M11.7516 20.7669L11.7516 23.0547M5.7178 18.2676L4.1000 19.8853M3.2185 12.2337L0.9306 12.2337M5.7178 6.1999L4.1000 4.5821M11.7516 3.7006L11.7516 1.4127M17.7855 6.1999L19.4032 4.5821" fill="none" stroke="currentColor" stroke-width="1.8499" stroke-linecap="round"/>"##,24.0),
        "speaker"|"speaker.fill"|"speaker.slash.fill" => (r##"<path d="M4 8h4l8-5v18l-8-5H4a1.5 1.5 0 0 1-1.5-1.5v-5A1.5 1.5 0 0 1 4 8Z"/>"##,24.0),
        "sound"|"speaker.wave.3.fill" => (r##"<path d="M2.5 9h4l5-4.5v15l-5-4.5h-4a1 1 0 0 1-1-1v-4a1 1 0 0 1 1-1Z"/><path d="M15 8a6 6 0 0 1 0 8M18 5a10 10 0 0 1 0 14M21 2a14 14 0 0 1 0 20" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round"/>"##,24.0),
        "output"|"airplay.audio"|"airplayaudio" => (r##"<circle cx="12" cy="12" r="10" opacity=".2"/><path d="M6.2 15.2a7 7 0 1 1 11.6 0M8.2 13.7a4.5 4.5 0 1 1 7.6 0M10.3 12.2a2 2 0 1 1 3.4 0" fill="none" stroke="currentColor" stroke-width="1.1" stroke-linecap="round"/><path d="m12 13 4.2 7H7.8Z"/>"##,24.0),
        "play"|"play.fill" => (r##"<path d="M6 3.8c0-1 .9-1.4 1.7-.9l13 8.2c.8.5.8 1.3 0 1.8l-13 8.2c-.8.5-1.7.1-1.7-.9Z"/>"##,24.0),
        "pause"|"pause.fill" => (r##"<rect x="5" y="3" width="5" height="18" rx="1.4"/><rect x="14" y="3" width="5" height="18" rx="1.4"/>"##,24.0),
        "previous"|"backward.fill" => (r##"<path d="M11 4.3v15.4c0 .8-.6 1.1-1.2.7L1 13c-.7-.5-.7-1.5 0-2l8.8-7.4c.6-.4 1.2-.1 1.2.7Zm12 0v15.4c0 .8-.6 1.1-1.2.7L13 13c-.7-.5-.7-1.5 0-2l8.8-7.4c.6-.4 1.2-.1 1.2.7Z"/>"##,24.0),
        "next"|"forward.fill" => (r##"<g transform="translate(24 0) scale(-1 1)"><path d="M11 4.3v15.4c0 .8-.6 1.1-1.2.7L1 13c-.7-.5-.7-1.5 0-2l8.8-7.4c.6-.4 1.2-.1 1.2.7Zm12 0v15.4c0 .8-.6 1.1-1.2.7L13 13c-.7-.5-.7-1.5 0-2l8.8-7.4c.6-.4 1.2-.1 1.2.7Z"/></g>"##,24.0),
        _ => return None,
    })
}

struct IconCache { target: ID2D1DeviceContext5, documents: HashMap<(String,u32),ID2D1SvgDocument> }
thread_local! { static ICONS: ManuallyDrop<std::cell::RefCell<Option<IconCache>>> = const { ManuallyDrop::new(std::cell::RefCell::new(None)) }; }

struct FontSymbols { face: IDWriteFontFace, units: f32, bounds: HashMap<u32,(u16,[f32;4])> }
thread_local! { static FONT_SYMBOLS: std::cell::RefCell<Option<Option<FontSymbols>>> = const { std::cell::RefCell::new(None) }; }

fn symbol_codepoint(name: &str) -> Option<u32> {
    Some(match name {
        "wifi"=>0x100647,"focus"|"moon.fill"=>0x1001ba,
        "speaker"|"speaker.fill"|"speaker.slash.fill"=>0x1002a1,
        "sound"|"speaker.wave.3.fill"=>0x1002a9,"output"|"airplay.audio"|"airplayaudio"=>0x100462,
        "play"|"play.fill"=>0x100284,"previous"|"backward.fill"=>0x10028a,"next"|"forward.fill"=>0x10028c,
        _=>return None,
    })
}

unsafe fn font_table(face: &IDWriteFontFace, tag: &[u8;4]) -> Option<Vec<u8>> {
    let mut data=std::ptr::null_mut(); let mut size=0; let mut context=std::ptr::null_mut(); let mut exists=Default::default();
    face.TryGetFontTable(u32::from_le_bytes(*tag),&mut data,&mut size,&mut context,&mut exists).ok()?;
    if !exists.as_bool() { return None }
    let bytes=if !data.is_null() && size<=64*1024*1024 { Some(std::slice::from_raw_parts(data as *const u8,size as usize).to_vec()) } else { None };
    face.ReleaseFontTable(context); bytes
}

unsafe fn load_font_symbols() -> Option<FontSymbols> {
    let mut collection=None; ui::dw().GetSystemFontCollection(&mut collection,false).ok()?;
    let collection=collection?; let mut index=0; let mut exists=Default::default();
    collection.FindFamilyName(w!("SF Pro"),&mut index,&mut exists).ok()?; if !exists.as_bool() { return None }
    let family=collection.GetFontFamily(index).ok()?;
    let base=family.GetFirstMatchingFont(DWRITE_FONT_WEIGHT_NORMAL,DWRITE_FONT_STRETCH_NORMAL,DWRITE_FONT_STYLE_NORMAL).ok()?.CreateFontFace().ok()?;
    let head=font_table(&base,b"head")?; let loca=font_table(&base,b"loca")?; let glyf=font_table(&base,b"glyf")?;
    let read16=|bytes:&[u8],at:usize|->Option<u16>{Some(u16::from_be_bytes(bytes.get(at..at+2)?.try_into().ok()?))};
    let units=read16(&head,18)? as f32; let long=read16(&head,50)?!=0;
    let mut bounds=HashMap::new();
    for name in ["wifi","focus","speaker","sound","output","play","previous","next"] {
        let cp=symbol_codepoint(name)?; let mut glyph=0;
        if base.GetGlyphIndices(&cp,1,&mut glyph).is_err()||glyph==0 { continue }
        let at=glyph as usize*if long {4}else{2};
        let offset=if long {u32::from_be_bytes(loca.get(at..at+4)?.try_into().ok()?) as usize} else {read16(&loca,at)? as usize*2};
        let mut bb=[0.0;4]; for (i,v) in bb.iter_mut().enumerate() {*v=read16(&glyf,offset+2+i*2)? as i16 as f32;}
        if bb[2]>bb[0]&&bb[3]>bb[1] {bounds.insert(cp,(glyph,bb));}
    }
    let face=base.cast::<IDWriteFontFace5>().ok().and_then(|face|face.GetFontResource().ok()).and_then(|resource|resource.CreateFontFace(DWRITE_FONT_SIMULATIONS_NONE,&[
        DWRITE_FONT_AXIS_VALUE{axisTag:DWRITE_FONT_AXIS_TAG_OPTICAL_SIZE,value:17.0},
        DWRITE_FONT_AXIS_VALUE{axisTag:DWRITE_FONT_AXIS_TAG_WIDTH,value:100.0},
        DWRITE_FONT_AXIS_VALUE{axisTag:DWRITE_FONT_AXIS_TAG_WEIGHT,value:475.0},
    ]).ok()).and_then(|face|face.cast::<IDWriteFontFace>().ok()).unwrap_or(base);
    Some(FontSymbols{face,units,bounds})
}

unsafe fn draw_font_symbol(dc:&ID2D1DeviceContext,name:&str,r:RectF,color:Cor)->bool {
    let Some(cp)=symbol_codepoint(name) else {return false};
    FONT_SYMBOLS.with(|cached| {
        let mut cached=cached.borrow_mut(); if cached.is_none() {*cached=Some(load_font_symbols());}
        let Some(symbols)=cached.as_ref().and_then(|s|s.as_ref()) else {return false};
        let Some(&(glyph,bounds))=symbols.bounds.get(&cp) else {return false};
        // The Electron fontIcon SVG pads the raw installed glyf box by 8.5%.
        let [x0,y0,x1,y1]=bounds; let pad=(x1-x0).max(y1-y0)*0.085;
        let (width,height)=(x1-x0+2.0*pad,y1-y0+2.0*pad);
        let k=((r.right-r.left)/width).min((r.bottom-r.top)/height); if !k.is_finite()||k<=0.0 {return false}
        let origin=pt(r.left+((r.right-r.left)-width*k)*0.5-(x0-pad)*k,
            r.top+((r.bottom-r.top)-height*k)*0.5+(y1+pad)*k);
        let Ok(brush)=dc.CreateSolidColorBrush(&color,None) else {return false};
        let advance=0.0; let mut run=DWRITE_GLYPH_RUN{fontFace:std::mem::ManuallyDrop::new(Some(symbols.face.clone())),fontEmSize:symbols.units*k,
            glyphCount:1,glyphIndices:&glyph,glyphAdvances:&advance,..Default::default()};
        dc.DrawGlyphRun(origin,&run,None,&brush,DWRITE_MEASURING_MODE_NATURAL);
        std::mem::ManuallyDrop::drop(&mut run.fontFace); true
    })
}

// Arquivos opcionais escolhidos pelo usuário, somente neste processo.
// A fonte e seus contornos não são incorporados nem distribuídos pelo Shell.
thread_local! {
    static LOCAL_ICONS:std::cell::RefCell<HashMap<String,Option<String>>>=std::cell::RefCell::new(HashMap::new());
}
/// O nome pedido e depois os outros nomes do mesmo desenho (os de icon_source), para uma pasta local com qualquer um deles.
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
/// False means no Electron icon/native SVG support, so caller can retain its existing icon fallback.
pub unsafe fn draw_icon(dc: &ID2D1DeviceContext, name: &str, r: RectF, color: Cor) -> bool {
    if draw_local_raster(dc,name,r,color){return true;}
    let local=local_icon_source(name);
    // Usa os contornos SF já instalados sem redesenhá-los ou engrossar o traço.
    // Nomes antigos do catálogo continuam válidos para os layouts salvos.
    let symbol=match name {
        "proprio.airdrop"|"sharing"=>"dot.radiowaves.left.and.right",
        "battery.25"=>"battery.25percent",
        other=>other,
    };
    if local.is_none() && !symbol.starts_with("proprio.") {
        if let (Ok(target),Ok(brush))=(dc.cast::<ID2D1RenderTarget>(),dc.CreateSolidColorBrush(&color,None)) {
            if comum::simbolo::draw_camadas(&target,symbol,r,&brush.cast().unwrap(),&[],0.45) {return true;}
        }
    }
    if local.is_none() && draw_font_symbol(dc,name,r,color) {return true}
    let (source,width)=if local.is_some(){("",24.0)}
        else {let Some(icon)=icon_source(name) else{return false;};icon};
    let Ok(target)=dc.cast::<ID2D1DeviceContext5>() else { return false };
    let byte=|v:f32| (v.clamp(0.0,1.0)*255.0).round() as u32;
    let rgba=(byte(color.r)<<24)|(byte(color.g)<<16)|(byte(color.b)<<8)|byte(color.a);
    let doc=ICONS.with(|cache| {
        let mut cache=cache.borrow_mut();
        if cache.as_ref().map(|c|c.target!=target).unwrap_or(true) { *cache=Some(IconCache {target:target.clone(),documents:HashMap::new()}); }
        let cache=cache.as_mut()?; let key=(name.to_string(),rgba);
        if let Some(document)=cache.documents.get(&key) { return Some(document.clone()) }
        let ink=format!("#{:06x}",rgba>>8);
        let source=source.replace("currentColor",&ink);
        let builtin=format!(r#"<svg xmlns="http://www.w3.org/2000/svg" width="{width}" height="24" viewBox="0 0 {width} 24" fill="{ink}" opacity="{}">{source}</svg>"#,color.a.clamp(0.0,1.0));
        let xml=local.as_ref().map(|svg|svg.replace("currentColor",&ink)
            .replace("<svg ",&format!("<svg opacity=\"{}\" ",color.a.clamp(0.0,1.0))))
            .unwrap_or(builtin);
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
        assert!(icon_source("proprio.bluetooth").is_some());
        assert!(icon_source("unported-extra-control").is_none());
    }
}
