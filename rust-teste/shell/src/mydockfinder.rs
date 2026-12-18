//! Integração com as janelas públicas do MyDockFinder. O Launchpad dele usa uma janela de ferramenta,
//! que o detector genérico de tela cheia ignora.
//!
//! `launchpad_on()` é chamado em caminhos quentes (pintura da Ilha, timer de 1 s, AppBar). Em vez de
//! enumerar `FindWindowExW` a cada chamada, guardamos o HWND do Launchpad num cache e validamos na
//! leitura. O hook de eventos só invalida/aquece o cache; se perder um evento, a validação na leitura
//! corrige — o comportamento observe exatamente o mesmo de antes, só com menos enumeração.

use std::sync::atomic::{AtomicBool, AtomicIsize, Ordering};

use comum::windows::core::*;
use comum::windows::Win32::Foundation::*;
use comum::windows::Win32::Graphics::Dwm::*;
use comum::windows::Win32::Graphics::Gdi::*;
use comum::windows::Win32::UI::Accessibility::*;
use comum::windows::Win32::UI::WindowsAndMessaging::*;

use crate::{bloqueio, ilha, shell};

/// HWND do MyDockAPP (janela principal do MDF), para invalidar `MDF_RUNNING` no DESTROY.
static MDF_HWND: AtomicIsize = AtomicIsize::new(0);
/// MDF ativo. Só guardamos o "sim"; o "não" é reverificado por `running()` (direção segura).
static MDF_RUNNING: AtomicBool = AtomicBool::new(false);
/// Último HWND de Launchpad visível conhecido (0 = nenhum).
static LP_HWND: AtomicIsize = AtomicIsize::new(0);

pub fn running() -> bool {
    if MDF_RUNNING.load(Ordering::Relaxed) {
        return true;
    }
    unsafe {
        let h = FindWindowW(w!("MyDockAPP"), None).unwrap_or_default();
        if h.0.is_null() {
            return false;
        }
        MDF_HWND.store(h.0 as isize, Ordering::Relaxed);
        MDF_RUNNING.store(true, Ordering::Relaxed);
        true
    }
}

/// Launchpad realmente visível (não minimizado, não cloaked). Não checa monitor: o chamador faz isso.
unsafe fn lp_visible(h: HWND) -> bool {
    if h.0.is_null() || !IsWindow(h).as_bool() || !IsWindowVisible(h).as_bool() || IsIconic(h).as_bool() {
        return false;
    }
    let mut cloaked = 0u32;
    let _ = DwmGetWindowAttribute(h, DWMWA_CLOAKED, &mut cloaked as *mut u32 as *mut _, 4);
    cloaked == 0
}

pub fn launchpad_on(mon: HMONITOR) -> Option<HWND> {
    unsafe {
        let mut mi = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
        if !GetMonitorInfoW(mon, &mut mi).as_bool() {
            return None;
        }
        let cached = HWND(LP_HWND.load(Ordering::Relaxed) as *mut _);
        let h = if !cached.0.is_null() && lp_visible(cached) {
            cached
        } else {
            // Cache inválido: enumera uma vez e guarda. Não limitar por monitor aqui — o mesmo
            // Launchpad serve de cache para todos os monitores; a interseção é decidida abaixo.
            let mut found = HWND::default();
            let mut h = HWND::default();
            while let Ok(next) = FindWindowExW(None, h, w!("MyDockLaunchpad"), None) {
                h = next;
                if lp_visible(h) {
                    found = h;
                    break;
                }
            }
            LP_HWND.store(found.0 as isize, Ordering::Relaxed);
            found
        };
        if h.0.is_null() {
            return None;
        }
        let mut r = RECT::default();
        let mut overlap = RECT::default();
        if GetWindowRect(h, &mut r).is_ok() && IntersectRect(&mut overlap, &r, &mi.rcMonitor).as_bool() {
            Some(h)
        } else {
            None
        }
    }
}

unsafe extern "system" fn launchpad_changed(_: HWINEVENTHOOK, ev: u32, h: HWND, obj: i32, child: i32, _: u32, _: u32) {
    if obj != OBJID_WINDOW.0 || child != CHILDID_SELF as i32 {
        return;
    }
    let hi = h.0 as isize;
    // Invalida sem depender do nome da classe (no DESTROY a janela pode já não responder).
    if ev == EVENT_OBJECT_DESTROY {
        if LP_HWND.load(Ordering::Relaxed) == hi {
            LP_HWND.store(0, Ordering::Relaxed);
        }
        if MDF_HWND.load(Ordering::Relaxed) == hi {
            MDF_HWND.store(0, Ordering::Relaxed);
            MDF_RUNNING.store(false, Ordering::Relaxed);
        }
    } else if ev == EVENT_OBJECT_HIDE && LP_HWND.load(Ordering::Relaxed) == hi {
        LP_HWND.store(0, Ordering::Relaxed);
    }
    let cls = shell::class_name(h);
    if ev == EVENT_OBJECT_SHOW {
        if cls == "MyDockLaunchpad" {
            LP_HWND.store(hi, Ordering::Relaxed);
        } else if cls == "MyDockAPP" {
            MDF_HWND.store(hi, Ordering::Relaxed);
            MDF_RUNNING.store(true, Ordering::Relaxed);
        }
    }
    if cls == "MyDockLaunchpad" {
        ilha::set_fullscreen(bloqueio::active());
    }
}

pub fn start() {
    // Semeia os caches no arranque (o hook só cobre mudanças depois de instalado).
    unsafe {
        let mdf = FindWindowW(w!("MyDockAPP"), None).unwrap_or_default();
        if !mdf.0.is_null() {
            MDF_HWND.store(mdf.0 as isize, Ordering::Relaxed);
            MDF_RUNNING.store(true, Ordering::Relaxed);
        }
        let mut lp = HWND::default();
        while let Ok(next) = FindWindowExW(None, lp, w!("MyDockLaunchpad"), None) {
            lp = next;
            if lp_visible(lp) {
                LP_HWND.store(lp.0 as isize, Ordering::Relaxed);
                break;
            }
        }
        SetWinEventHook(EVENT_OBJECT_DESTROY, EVENT_OBJECT_HIDE, None, Some(launchpad_changed), 0, 0, WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS);
    }
}
