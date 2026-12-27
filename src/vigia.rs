//! Avisa quando algo muda nas pastas do usuário. Entre uma mudança e outra, a thread só espera.

use std::path::PathBuf;
use std::time::Duration;
use windows::Win32::Foundation::{CloseHandle, HANDLE, WAIT_OBJECT_0, WAIT_TIMEOUT};
use windows::Win32::Storage::FileSystem::{
    FILE_NOTIFY_CHANGE_DIR_NAME, FILE_NOTIFY_CHANGE_FILE_NAME, FILE_NOTIFY_CHANGE_LAST_WRITE,
    FindCloseChangeNotification, FindFirstChangeNotificationW, FindNextChangeNotification,
};
use windows::Win32::System::Threading::{CreateEventW, INFINITE, SetEvent, WaitForMultipleObjects};
use windows_core::HSTRING;

/// Copiar muitas fotos gera muitos avisos: só vale o silêncio depois deles.
const CALMA: Duration = Duration::from_millis(1500);
/// O Windows espera por até 64 de uma vez, e um deles é o de parar.
const MAXIMO: usize = 63;

/// Para de vigiar ao ser descartada.
pub struct Vigia(isize);

impl Drop for Vigia {
    fn drop(&mut self) {
        // SAFETY: o evento é deste valor; quem o fecha é a thread, depois de vê-lo.
        unsafe { _ = SetEvent(HANDLE(self.0 as _)) };
    }
}

pub fn vigiar(pastas: Vec<PathBuf>, avisar: impl Fn() + Send + 'static) -> Option<Vigia> {
    // SAFETY: cria um evento sem nome, só deste processo.
    let parar = unsafe { CreateEventW(None, true, false, None).ok()? }.0 as isize;
    let t = std::thread::Builder::new().name("vigia".into()).spawn(move || {
        let parar = HANDLE(parar as _);
        let mut v = vec![parar];
        // SAFETY: os textos vivem durante as chamadas, e cada vigia é fechada uma vez, no fim.
        unsafe {
            let o_que = FILE_NOTIFY_CHANGE_FILE_NAME | FILE_NOTIFY_CHANGE_DIR_NAME | FILE_NOTIFY_CHANGE_LAST_WRITE;
            v.extend(
                pastas
                    .iter()
                    .take(MAXIMO)
                    .filter_map(|p| FindFirstChangeNotificationW(&HSTRING::from(p.as_path()), true, o_que).ok()),
            );
            let mut mudou = false;
            while v.len() > 1 {
                let prazo = if mudou { CALMA.as_millis() as u32 } else { INFINITE };
                let r = WaitForMultipleObjects(&v, false, prazo);
                let i = r.0.wrapping_sub(WAIT_OBJECT_0.0) as usize;
                if r == WAIT_TIMEOUT {
                    mudou = false;
                    avisar();
                } else if i == 0 || i >= v.len() {
                    break;
                } else {
                    mudou = true;
                    if FindNextChangeNotification(v[i]).is_err() {
                        // A pasta sumiu, como em um pen drive retirado.
                        _ = FindCloseChangeNotification(v.remove(i));
                    }
                }
            }
            for h in v.drain(1..) {
                _ = FindCloseChangeNotification(h);
            }
            _ = WaitForMultipleObjects(&[parar], false, INFINITE);
            _ = CloseHandle(parar);
        }
    });
    t.ok().map(|_| Vigia(parar))
}
