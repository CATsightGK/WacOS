//! Compatibilidade de área de trabalho com o MyDockFinder (MDF).
//!
//! O Windows reserva a área de trabalho somando as bordas dos AppBars registrados. O MDF registra
//! a borda de baixo; a barra de menus do WacOS, porém, era desenhada à mão com SPI_SETWORKAREA.
//! Quando o MDF reenvia ABM_SETPOS, o Explorer recalcula a área sem conhecer a barra e devolve o
//! topo para 0 — as janelas maximizadas sobem por cima da barra e o WacOS volta a competir pela
//! área, num vaivém de 1 a 2 s.
//!
//! A correção de raiz: enquanto o MDF estiver ativo, registrar a barra de menus como AppBar do
//! topo. Assim o Explorer soma "45 px em cima + faixa do MDF embaixo" de uma vez, sem segundo
//! gestor de área. Sem MDF, nada muda (o WacOS continua dono da própria área). Registrar/remover
//! é idempotente e acompanha a barra aparecendo/sumindo (imersivo, ocultar, desligada, embaixo).

use std::sync::atomic::{AtomicBool, AtomicI32, AtomicIsize, AtomicU32, Ordering};

use comum::windows::core::*;
use comum::windows::Win32::Foundation::*;
use comum::windows::Win32::Graphics::Gdi::{GetMonitorInfoW, MonitorFromWindow, HMONITOR, MONITORINFO, MONITOR_DEFAULTTOPRIMARY};
use comum::windows::Win32::UI::Shell::*;
use comum::windows::Win32::UI::WindowsAndMessaging::{
    *, SystemParametersInfoW, SPI_SETWORKAREA, SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS,
};

use crate::{log, menubar, mydockfinder, shell};

/// registrado agora (topo Reservado pelo Explorer)
static REGISTRADO: AtomicBool = AtomicBool::new(false);
/// mensagem privada com que o Explorer avisa ABN_POSCHANGED
static CALLBACK: AtomicU32 = AtomicU32::new(0);
/// janela usada como AppBar (a barra principal)
static APPBAR_HWND: AtomicIsize = AtomicIsize::new(0);
/// último estado confirmado por setpos: (hwnd, monitor, topo). Evita renegociar a faixa
/// a cada segundo quando nada mudou (o usuário pediu para não "disputar" a área em regime estável).
static LAST_HWND: AtomicIsize = AtomicIsize::new(0);
static LAST_MON: AtomicIsize = AtomicIsize::new(0);
static LAST_TOP: AtomicI32 = AtomicI32::new(-1);

fn callback_msg() -> u32 {
    let v = CALLBACK.load(Ordering::Relaxed);
    if v != 0 {
        return v;
    }
    let m = unsafe { RegisterWindowMessageW(w!("WacOSMenuBarAppBar")) };
    let m = if m == 0 { WM_USER + 0x51 } else { m };
    CALLBACK.store(m, Ordering::Relaxed);
    m
}

pub fn is_active() -> bool {
    REGISTRADO.load(Ordering::Relaxed)
}

/// chamada do WndProc da barra: o Explorer pede para o AppBar confirmar a faixa depois de recalcular
pub fn on_message(h: HWND, m: u32, w_: WPARAM) -> bool {
    if !REGISTRADO.load(Ordering::Relaxed) {
        return false;
    }
    if m == callback_msg() && w_.0 as u32 == ABN_POSCHANGED {
        unsafe { let _ = setpos(h); }
        return true;
    }
    false
}

unsafe fn setpos(h: HWND) -> bool {
    let hm = unsafe { MonitorFromWindow(h, MONITOR_DEFAULTTOPRIMARY) };
    let topo = menubar::reserved_on(hm);
    if topo <= 0 {
        return false;
    }
    setpos_with(h, hm, topo)
}

/// Negocia a faixa com o Explorer e guarda o estado confirmado. `on_message` (ABN_POSCHANGED)
/// chama sempre — o Explorer pediu de propósito; `sync` só chama quando o estado mudou.
unsafe fn setpos_with(h: HWND, hm: HMONITOR, topo: i32) -> bool {
    let mut mi = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
    if !GetMonitorInfoW(hm, &mut mi).as_bool() {
        return false;
    }
    let mut d = APPBARDATA {
        cbSize: std::mem::size_of::<APPBARDATA>() as u32,
        hWnd: h,
        uCallbackMessage: callback_msg(),
        uEdge: ABE_TOP,
        rc: RECT { left: mi.rcMonitor.left, top: mi.rcMonitor.top, right: mi.rcMonitor.right, bottom: mi.rcMonitor.top + topo },
        lParam: LPARAM(0),
    };
    SHAppBarMessage(ABM_QUERYPOS, &mut d);
    SHAppBarMessage(ABM_SETPOS, &mut d);
    // O Explorer às vezes só recalcula a área quando outro AppBar (MDF) se re-registra;
    // até lá o topo fica em 0 e a barra fica coberta. Corrige uma vez, em silêncio, sem
    // broadcast — não é um laço de disputa, só fecha a janela de inicialização.
    bootstrap_work_area(hm, topo);
    LAST_HWND.store(h.0 as isize, Ordering::Relaxed);
    LAST_MON.store(hm.0 as isize, Ordering::Relaxed);
    LAST_TOP.store(topo, Ordering::Relaxed);
    true
}

/// Só na transição para o modo AppBar: alinha a área de trabalho com a faixa que acabou
/// de ser registrada caso o Explorer ainda não tenha recalculado. Sem SENDCHANGE e sem
/// aviso às janelas; o Explorer passa a ser o dono da área logo em seguida.
fn bootstrap_work_area(hm: HMONITOR, topo: i32) {
    let mut mi = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
    if !unsafe { GetMonitorInfoW(hm, &mut mi) }.as_bool() {
        return;
    }
    let quero = mi.rcMonitor.top + topo;
    if mi.rcWork.top >= quero {
        return;
    }
    let mut want = mi.rcWork;
    want.top = quero;
    unsafe {
        let _ = SystemParametersInfoW(
            SPI_SETWORKAREA,
            0,
            Some(&mut want as *mut _ as *mut _),
            SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
        );
    }
    log!("appbar: área de trabalho alinhada ao topo no registro ({})", quero);
}

unsafe fn register(h: HWND) {
    let mut d = APPBARDATA {
        cbSize: std::mem::size_of::<APPBARDATA>() as u32,
        hWnd: h,
        uCallbackMessage: callback_msg(),
        uEdge: ABE_TOP,
        rc: RECT::default(),
        lParam: LPARAM(0),
    };
    if SHAppBarMessage(ABM_NEW, &mut d) == 0 {
        return;
    }
    APPBAR_HWND.store(h.0 as isize, Ordering::Relaxed);
    REGISTRADO.store(true, Ordering::Relaxed);
    setpos(h);
    log!("appbar: barra de menus registrada no topo (compatibilidade MyDockFinder)");
}

unsafe fn unregister() {
    let k = APPBAR_HWND.swap(0, Ordering::Relaxed);
    if k == 0 {
        REGISTRADO.store(false, Ordering::Relaxed);
        return;
    }
    let mut d = APPBARDATA {
        cbSize: std::mem::size_of::<APPBARDATA>() as u32,
        hWnd: HWND(k as *mut _),
        uCallbackMessage: callback_msg(),
        uEdge: ABE_TOP,
        rc: RECT::default(),
        lParam: LPARAM(0),
    };
    SHAppBarMessage(ABM_REMOVE, &mut d);
    REGISTRADO.store(false, Ordering::Relaxed);
    LAST_HWND.store(0, Ordering::Relaxed);
    LAST_MON.store(0, Ordering::Relaxed);
    LAST_TOP.store(-1, Ordering::Relaxed);
    log!("appbar: barra de menus saiu do AppBar (MyDockFinder não ativo)");
}

/// Chamada periodicamente (timer de 1 s). Só atua quando o MDF está ativo; o estado da barra
/// (imersivo/ocultar/desligada/embaixo) decide registrar, manter ou remover.
pub fn sync() {
    if shell::foto() {
        return;
    }
    let mdf = mydockfinder::running();
    let h = menubar::hwnd();
    let hm = if h.0.is_null() {
        HMONITOR::default()
    } else {
        unsafe { MonitorFromWindow(h, MONITOR_DEFAULTTOPRIMARY) }
    };
    let topo = if hm.0.is_null() { 0 } else { menubar::reserved_on(hm) };
    let want = mdf && topo > 0;
    unsafe {
        if !want {
            if REGISTRADO.load(Ordering::Relaxed) {
                unregister();
            }
            return;
        }
        if !REGISTRADO.load(Ordering::Relaxed) {
            register(h);
            return;
        }
        // Regime estável: não renegocia a faixa a cada segundo. Só quando a janela, o monitor
        // ou a altura reservada mudou; ABN_POSCHANGED continua forcando via on_message.
        let changed = LAST_HWND.load(Ordering::Relaxed) != h.0 as isize
            || LAST_MON.load(Ordering::Relaxed) != hm.0 as isize
            || LAST_TOP.load(Ordering::Relaxed) != topo;
        if changed {
            setpos_with(h, hm, topo);
        }
    }
}

/// Chamada ao desligar o Shell: devolve a borda ao Explorer antes de sair.
pub fn stop() {
    unsafe { unregister() };
}
