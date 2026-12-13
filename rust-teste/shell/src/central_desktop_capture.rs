//! Cena privada do DWM para a Central: conserva sombras nativas fora do retângulo
//! de cada app. A exclusão vale só para esta cena; nenhuma janela recebe WDA_EXCLUDEFROMCAPTURE.
use comum::windows::{
    core::*,
    Foundation::{Numerics::Vector2, TimeSpan, TypedEventHandler},
    Graphics::{
        Capture::*,
        DirectX::{Direct3D11::IDirect3DDevice, DirectXPixelFormat},
    },
    Win32::{
        Foundation::*,
        Graphics::{
            Direct2D::*,
            Direct3D11::*,
            DirectComposition::*,
            Dwm::*,
            Dxgi::{Common::*, IDXGIDevice},
        },
        System::{LibraryLoader::*, Threading::GetCurrentProcessId, WinRT::Direct3D11::*},
        UI::WindowsAndMessaging::*,
    },
    UI::Composition::{Compositor, Visual},
};
use std::{
    ffi::c_void,
    sync::atomic::{AtomicU64, Ordering},
    sync::{Arc, Mutex},
    time::Instant,
};

// Interfaces opcionais do compositor, obtidas dinamicamente. Se o contrato não
// existir neste Windows, a montagem anterior por janela continua funcionando.
windows_core::imp::define_interface!(
    InteropFactory,
    InteropFactoryVtbl,
    0x22118adf_23f1_4801_bcfa_66cbf48cc51b
);
#[repr(C)]
pub struct InteropFactoryVtbl {
    base: windows_core::IInspectable_Vtbl,
    create: unsafe extern "system" fn(
        *mut c_void,
        *mut c_void,
        *mut c_void,
        *const GUID,
        *mut *mut c_void,
    ) -> HRESULT,
    check: unsafe extern "system" fn(*mut c_void, *mut bool, *mut bool) -> HRESULT,
}
type CreateScene =
    unsafe extern "system" fn(HWND, *mut c_void, *mut *mut c_void, *mut isize) -> HRESULT;
type UpdateScene = unsafe extern "system" fn(
    isize,
    *const HWND,
    u32,
    *const HWND,
    u32,
    *mut RECT,
    *mut SIZE,
    u32,
) -> HRESULT;
type CreateThumbnail = unsafe extern "system" fn(
    HWND,
    HWND,
    u32,
    *const DWM_THUMBNAIL_PROPERTIES,
    *mut c_void,
    *mut *mut c_void,
    *mut isize,
) -> HRESULT;
type SetAttribute = unsafe extern "system" fn(HWND, *const Attribute) -> BOOL;
#[repr(C)]
struct Attribute {
    kind: u32,
    data: *mut c_void,
    size: usize,
}
unsafe extern "system" fn scene_proc(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    DefWindowProcW(h, m, w, l)
}

struct Window(HWND);
impl Drop for Window {
    fn drop(&mut self) {
        unsafe {
            let _ = DestroyWindow(self.0);
        }
    }
}
struct Thumbnail(isize);
impl Drop for Thumbnail {
    fn drop(&mut self) {
        unsafe {
            let _ = DwmUnregisterThumbnail(self.0);
        }
    }
}
#[derive(Default)]
struct Latest {
    frame: Option<Direct3D11CaptureFrame>,
    generation: u64,
    timing: [f64; 2],
}
static GENERATION: AtomicU64 = AtomicU64::new(1 << 63);
fn trace_latency() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| std::env::var_os("WACOS_CC_LATENCY").is_some())
}

pub(crate) struct DesktopScene {
    window: Window,
    thumbnail: Thumbnail,
    _wallpaper: Option<Thumbnail>,
    update: UpdateScene,
    compositor: Compositor,
    device: IDCompositionDevice2,
    _root: IDCompositionVisual2,
    _target: IDCompositionTarget,
    _visual: Visual,
    session: Option<GraphicsCaptureSession>,
    pool: Option<Direct3D11CaptureFramePool>,
    latest: Arc<Mutex<Latest>>,
    monitor: RECT,
    texture: ID3D11Texture2D,
    generation: u64,
    timing: [f64; 4],
    interval: i64,
    started: Instant,
}

// A cena só é criada, atualizada e descartada na thread da interface. O callback
// da captura compartilha apenas Latest; nunca toca no compositor nem no contexto D3D.
impl DesktopScene {
    pub(crate) fn start(d3d: &ID3D11Device, monitor: RECT) -> Result<Self> {
        unsafe {
            let module = GetModuleHandleW(None)?;
            RegisterClassW(&WNDCLASSW {
                lpfnWndProc: Some(scene_proc),
                hInstance: module.into(),
                lpszClassName: w!("ShellCentralCena"),
                ..Default::default()
            });
            let window = Window(CreateWindowExW(
                WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_NOREDIRECTIONBITMAP,
                w!("ShellCentralCena"),
                w!(""),
                WS_POPUP,
                GetSystemMetrics(SM_XVIRTUALSCREEN) + GetSystemMetrics(SM_CXVIRTUALSCREEN) + 100,
                monitor.top,
                monitor.right - monitor.left,
                monitor.bottom - monitor.top,
                None,
                None,
                module,
                None,
            )?);
            let user = GetModuleHandleW(w!("user32.dll"))?;
            let set: SetAttribute = std::mem::transmute(
                GetProcAddress(user, s!("SetWindowCompositionAttribute"))
                    .ok_or(Error::from(E_NOTIMPL))?,
            );
            let mut on = BOOL(1);
            // O host fica fora de todos os monitores e nunca recebe foco ou entrada.
            if !set(
                window.0,
                &Attribute {
                    kind: 13,
                    data: &mut on as *mut _ as _,
                    size: 4,
                },
            )
            .as_bool()
            {
                return Err(Error::from_win32());
            }
            let dx: IDXGIDevice = d3d.cast()?;
            let d2d_factory: ID2D1Factory1 =
                D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)?;
            let d2d = d2d_factory.CreateDevice(&dx)?;
            let interop = factory::<Compositor, InteropFactory>()?;
            let mut raw = std::ptr::null_mut();
            (interop.vtable().create)(
                interop.as_raw(),
                d2d.as_raw(),
                std::ptr::null_mut(),
                &IUnknown::IID,
                &mut raw,
            )
            .ok()?;
            if raw.is_null() {
                return Err(Error::from(E_FAIL));
            }
            let unknown = IUnknown::from_raw(raw);
            let compositor: Compositor = unknown.cast()?;
            let desktop: IDCompositionDesktopDevice = unknown.cast()?;
            let device: IDCompositionDevice2 = unknown.cast()?;
            let root = device.CreateVisual()?;
            let target = desktop.CreateTargetForHwnd(window.0, true)?;
            target.SetRoot(&root)?;
            let dll = GetModuleHandleW(w!("dwmapi.dll"))?;
            let wallpaper = wallpaper_visual(window.0, &desktop, &root, dll, monitor)?;
            let create: CreateScene = std::mem::transmute(
                GetProcAddress(dll, PCSTR(163usize as *const u8)).ok_or(Error::from(E_NOTIMPL))?,
            );
            let update: UpdateScene = std::mem::transmute(
                GetProcAddress(dll, PCSTR(164usize as *const u8)).ok_or(Error::from(E_NOTIMPL))?,
            );
            let mut id = 0;
            let mut raw = std::ptr::null_mut();
            create(window.0, desktop.as_raw(), &mut raw, &mut id).ok()?;
            let thumbnail = Thumbnail(id);
            if raw.is_null() {
                return Err(Error::from(E_FAIL));
            }
            let scene = IDCompositionVisual::from_raw(raw);
            // Sem referência, FALSE insere acima de todos os irmãos; TRUE fica abaixo.
            root.AddVisual(&scene, false, None)?;
            let visual: Visual = root.cast()?;
            let width = monitor.right - monitor.left;
            let height = monitor.bottom - monitor.top;
            if width <= 0 || height <= 0 {
                return Err(Error::from(E_INVALIDARG));
            }
            visual.SetSize(Vector2 {
                X: width as f32,
                Y: height as f32,
            })?;
            let item = GraphicsCaptureItem::CreateFromVisual(&visual)?;
            let capture_device: IDirect3DDevice =
                CreateDirect3D11DeviceFromDXGIDevice(&dx)?.cast()?;
            let pool = Direct3D11CaptureFramePool::CreateFreeThreaded(
                &capture_device,
                DirectXPixelFormat::B8G8R8A8UIntNormalized,
                2,
                item.Size()?,
            )?;
            let latest = Arc::new(Mutex::new(Latest::default()));
            let weak = Arc::downgrade(&latest);
            pool.FrameArrived(
                &TypedEventHandler::<Direct3D11CaptureFramePool, IInspectable>::new(
                    move |pool, _| {
                        let (Some(pool), Some(latest)) = (pool.as_ref(), weak.upgrade()) else {
                            return Ok(());
                        };
                        let Ok(mut frame) = pool.TryGetNextFrame() else {
                            return Ok(());
                        };
                        // Não acumula ping: consome o quadro mais recente disponível.
                        while let Ok(newer) = pool.TryGetNextFrame() {
                            frame = newer;
                        }
                        let timing = if trace_latency() {
                            [
                                frame
                                    .SystemRelativeTime()
                                    .map(|t| t.Duration as f64 / 10_000.0)
                                    .unwrap_or(0.0),
                                crate::anim::now(),
                            ]
                        } else {
                            [0.0; 2]
                        };
                        let old = {
                            let mut value = latest.lock().unwrap();
                            value.generation = GENERATION.fetch_add(1, Ordering::Relaxed);
                            value.timing = timing;
                            value.frame.replace(frame)
                        };
                        drop(old);
                        crate::backdrop::rg::desktop_frame_ready();
                        Ok(())
                    },
                ),
            )?;
            let session = pool.CreateCaptureSession(&item)?;
            let _ = session.SetIsCursorCaptureEnabled(false);
            let _ = session.SetIsBorderRequired(false);
            let interval = if crate::leve::economia() { 33 } else { 0 };
            session.SetMinUpdateInterval(TimeSpan {
                Duration: interval * 10_000,
            })?;
            let desc = D3D11_TEXTURE2D_DESC {
                Width: width as u32,
                Height: height as u32,
                MipLevels: 1,
                ArraySize: 1,
                Format: DXGI_FORMAT_B8G8R8A8_UNORM,
                SampleDesc: DXGI_SAMPLE_DESC {
                    Count: 1,
                    Quality: 0,
                },
                Usage: D3D11_USAGE_DEFAULT,
                BindFlags: D3D11_BIND_SHADER_RESOURCE.0 as u32,
                ..Default::default()
            };
            let mut texture = None;
            d3d.CreateTexture2D(&desc, None, Some(&mut texture))?;
            let mut result = Self {
                window,
                thumbnail,
                _wallpaper: wallpaper,
                update,
                compositor,
                device,
                _root: root,
                _target: target,
                _visual: visual,
                session: Some(session),
                pool: Some(pool),
                latest,
                monitor,
                texture: texture.ok_or(Error::from(E_FAIL))?,
                generation: 0,
                timing: [0.0; 4],
                interval,
                started: Instant::now(),
            };
            result.refresh()?;
            let _ = ShowWindow(result.window.0, SW_SHOWNOACTIVATE);
            result.session.as_ref().unwrap().StartCapture()?;
            crate::log!(
                "central cena DWM: captura visual sem exclusão de screenshots ({}x{})",
                width,
                height
            );
            Ok(result)
        }
    }

    pub(crate) fn refresh(&mut self) -> Result<()> {
        let mut exclusions = exclusions();
        exclusions.push(self.window.0);
        exclusions.sort_unstable_by_key(|h| h.0 as usize);
        exclusions.dedup();
        let interval = if crate::leve::economia() { 33 } else { 0 };
        if self.interval != interval {
            self.session
                .as_ref()
                .ok_or(Error::from(E_FAIL))?
                .SetMinUpdateInterval(TimeSpan {
                    Duration: interval * 10_000,
                })?;
            self.interval = interval;
        }
        // Mesmo conjunto de exclusões: posições, ordem e janelas normais podem ter mudado.
        let mut source = self.monitor;
        let mut size = SIZE {
            cx: source.right - source.left,
            cy: source.bottom - source.top,
        };
        unsafe {
            (self.update)(
                self.thumbnail.0,
                std::ptr::null(),
                0,
                exclusions.as_ptr(),
                exclusions.len() as u32,
                &mut source,
                &mut size,
                1,
            )
            .ok()?;
            self.device.Commit()?;
        }
        Ok(())
    }

    pub(crate) fn timing(&self) -> [f64; 4] {
        self.timing
    }

    pub(crate) fn pending(&self) -> bool {
        self.started.elapsed().as_millis() < 500
    }

    pub(crate) fn sample(
        &mut self,
        context: &ID3D11DeviceContext,
    ) -> Option<(u64, RECT, ID3D11Texture2D)> {
        let latest = self.latest.lock().unwrap();
        if latest.generation != self.generation {
            let frame = latest.frame.as_ref()?;
            let size = frame.ContentSize().ok()?;
            if size.Width != self.monitor.right - self.monitor.left
                || size.Height != self.monitor.bottom - self.monitor.top
            {
                return None;
            }
            let access: IDirect3DDxgiInterfaceAccess = frame.Surface().ok()?.cast().ok()?;
            let source: ID3D11Texture2D = unsafe { access.GetInterface().ok()? };
            // A textura da pool pode ser reciclada assim que o quadro é solto.
            // Copia na GPU sob a trava, para o shader nunca ler um quadro reutilizado.
            let begin = if trace_latency() {
                crate::anim::now()
            } else {
                0.0
            };
            unsafe {
                context.CopyResource(&self.texture, &source);
            }
            self.generation = latest.generation;
            self.timing = [
                latest.timing[0],
                latest.timing[1],
                begin,
                if trace_latency() {
                    crate::anim::now()
                } else {
                    0.0
                },
            ];
        }
        (self.generation != 0).then(|| (self.generation, self.monitor, self.texture.clone()))
    }
}

// A cena multijanela não inclui a camada de papel de parede do DWM. Mantém ela
// no fundo também no teste isolado, onde a Mesa do WacOS pode nem estar aberta.
unsafe fn wallpaper_visual(
    host: HWND,
    device: &IDCompositionDesktopDevice,
    root: &IDCompositionVisual2,
    dll: HMODULE,
    monitor: RECT,
) -> Result<Option<Thumbnail>> {
    let Ok(source) = FindWindowW(w!("Progman"), None) else {
        return Ok(None);
    };
    let Some(address) = GetProcAddress(dll, PCSTR(147usize as *const u8)) else {
        return Ok(None);
    };
    let create: CreateThumbnail = std::mem::transmute(address);
    let mut bounds = RECT::default();
    GetWindowRect(source, &mut bounds)?;
    let props = DWM_THUMBNAIL_PROPERTIES {
        dwFlags: DWM_TNP_RECTDESTINATION
            | DWM_TNP_RECTSOURCE
            | DWM_TNP_VISIBLE
            | DWM_TNP_OPACITY
            | DWM_TNP_SOURCECLIENTAREAONLY
            | 0x04000000,
        rcDestination: RECT {
            left: 0,
            top: 0,
            right: monitor.right - monitor.left,
            bottom: monitor.bottom - monitor.top,
        },
        rcSource: RECT {
            left: monitor.left - bounds.left,
            top: monitor.top - bounds.top,
            right: monitor.right - bounds.left,
            bottom: monitor.bottom - bounds.top,
        },
        opacity: 255,
        fVisible: TRUE,
        fSourceClientAreaOnly: FALSE,
    };
    let (mut raw, mut id) = (std::ptr::null_mut(), 0);
    create(host, source, 2, &props, device.as_raw(), &mut raw, &mut id).ok()?;
    let thumbnail = Thumbnail(id);
    if raw.is_null() {
        return Err(Error::from(E_FAIL));
    }
    let visual = IDCompositionVisual::from_raw(raw);
    root.AddVisual(&visual, true, None)?;
    Ok(Some(thumbnail))
}

impl Drop for DesktopScene {
    fn drop(&mut self) {
        let session = self.session.take();
        let pool = self.pool.take();
        let frame = self.latest.lock().unwrap().frame.take();
        // O Close da captura pode esperar pelo DWM: não bloqueia a animação de saída.
        std::thread::spawn(move || {
            if let Some(session) = session {
                let _ = session.Close();
            }
            if let Some(pool) = pool {
                let _ = pool.Close();
            }
            if let Some(frame) = frame {
                let _ = frame.Close();
            }
        });
        let _ = self.compositor.Close();
    }
}

fn exclusions() -> Vec<HWND> {
    unsafe extern "system" fn window(h: HWND, data: LPARAM) -> BOOL {
        let list = &mut *(data.0 as *mut Vec<HWND>);
        let mut pid = 0;
        GetWindowThreadProcessId(h, Some(&mut pid));
        // A Central e seu fundo entram na exclusão ainda escondidos: o primeiro
        // quadro publicado não pode conter a própria Central.
        if pid != GetCurrentProcessId() && !IsWindowVisible(h).as_bool() {
            return TRUE;
        }
        let class = crate::shell::class_name(h);
        let ex = GetWindowLongPtrW(h, GWL_EXSTYLE) as u32;
        let mut affinity = 0;
        let protected = GetWindowDisplayAffinity(h, &mut affinity).is_ok() && affinity != 0;
        if exclude_window(&class, pid == GetCurrentProcessId(), ex, protected) {
            list.push(h);
        }
        TRUE
    }
    let mut result = Vec::new();
    unsafe {
        let _ = EnumWindows(Some(window), LPARAM(&mut result as *mut _ as isize));
    }
    result
}

fn exclude_window(class: &str, own: bool, ex: u32, protected: bool) -> bool {
    let shadow = matches!(class, "ShellSombra" | "MacJanelaSombra");
    let _ = own; // A regra da cena é a mesma para janelas de outros processos.
    let overlay_styles = WS_EX_LAYERED.0 | WS_EX_NOACTIVATE.0;
    let overlay =
        !shadow && (ex & WS_EX_TRANSPARENT.0 != 0 || ex & overlay_styles == overlay_styles);
    class.starts_with("ShellCentral") || overlay || protected
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scene_keeps_both_shadow_classes_and_opaque_apps() {
        let styles = WS_EX_LAYERED.0 | WS_EX_TRANSPARENT.0 | WS_EX_NOACTIVATE.0;
        for class in ["ShellSombra", "MacJanelaSombra"] {
            for own in [false, true] {
                assert!(!exclude_window(class, own, styles, false));
            }
        }
        assert!(!exclude_window("Chrome_WidgetWin_1", false, 0, false));
        assert!(!exclude_window("SequoiaMesa", true, 0, false));
    }

    #[test]
    fn scene_excludes_glass_overlays_and_protected_content() {
        for own in [false, true] {
            for class in [
                "ShellCentral",
                "ShellCentralFundo",
                "ShellCentralVeu",
                "ShellCentralCena",
            ] {
                assert!(exclude_window(class, own, 0, false));
            }
        }
        assert!(!exclude_window("ShellDock", true, 0, false));
        assert!(exclude_window("Overlay", false, WS_EX_TRANSPARENT.0, false));
        assert!(exclude_window("Protected", false, 0, true));
        assert!(exclude_window("ShellSombra", false, 0, true));
    }
}
