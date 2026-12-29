//! Pedidos diretos ao Windows: janela, lixeira, área de transferência e programas.
//!
//! Nos blocos `unsafe`, os textos e as estruturas vivem durante as chamadas e a janela é a do próprio app. O
//! que foge disto está explicado no lugar.

use nucleo::atualizacao;
use nucleo::decod::{Imagem, wic};
use std::cell::{Cell, OnceCell, RefCell};
use std::ffi::c_void;
use std::path::{Path, PathBuf};
use windows::Storage::StorageFile;
use windows::System::UserProfile::LockScreen;
use windows::Win32::Foundation::{GlobalFree, HANDLE, HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{GetMonitorInfoW, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromWindow};
use windows::Win32::System::Com::{
    CLSCTX_ALL, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx, CoTaskMemFree,
};
use windows::Win32::System::DataExchange::{
    CloseClipboard, EmptyClipboard, OpenClipboard, RegisterClipboardFormatW, SetClipboardData,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Memory::{GMEM_MOVEABLE, GlobalAlloc, GlobalLock, GlobalUnlock};
use windows::Win32::System::Ole::{CF_DIB, CF_HDROP, CF_UNICODETEXT};
use windows::Win32::System::Power::{ES_CONTINUOUS, ES_DISPLAY_REQUIRED, SetThreadExecutionState};
use windows::Win32::System::Registry::{HKEY_CURRENT_USER, REG_SZ, RegSetKeyValueW};
use windows::Win32::System::Threading::{GetCurrentThread, SetThreadPriority, THREAD_MODE_BACKGROUND_BEGIN};
use windows::Win32::UI::Input::KeyboardAndMouse::{GetKeyState, VIRTUAL_KEY, VK_CONTROL, VK_SHIFT};
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{HSTRING, PCWSTR, w};
use windows_reactor::Icon;

/// O mesmo número usado no `build.rs`.
const ICONE: usize = 1;

fn da(janela: isize) -> HWND {
    HWND(janela as *mut c_void)
}

/// Pixels por ponto lógico no monitor da janela.
pub fn escala(janela: isize) -> f64 {
    match unsafe { windows::Win32::UI::HiDpi::GetDpiForWindow(da(janela)) } {
        0 => 1.0,
        n => f64::from(n) / 96.0,
    }
}

pub fn por_icone(janela: isize) {
    // SAFETY: o número no lugar do nome é previsto por LoadImageW.
    unsafe {
        let modulo = GetModuleHandleW(None).unwrap_or_default();
        for (tipo, l, a) in [(ICON_SMALL, SM_CXSMICON, SM_CYSMICON), (ICON_BIG, SM_CXICON, SM_CYICON)] {
            if let Ok(i) = LoadImageW(
                Some(modulo.into()),
                PCWSTR(ICONE as *const u16),
                IMAGE_ICON,
                GetSystemMetrics(l),
                GetSystemMetrics(a),
                LR_DEFAULTCOLOR,
            ) {
                SendMessageW(
                    da(janela),
                    WM_SETICON,
                    Some(WPARAM(tipo as usize)),
                    Some(LPARAM(i.0 as isize)),
                );
            }
        }
    }
}

type Minimizou = Box<dyn Fn(bool)>;

thread_local! {
    static FOCOU: RefCell<Option<Box<dyn Fn()>>> = const { RefCell::new(None) };
    static MINIMIZOU: RefCell<Option<Minimizou>> = const { RefCell::new(None) };
    static ANTES: Cell<Option<(isize, WINDOWPLACEMENT)>> = const { Cell::new(None) };
}

/// Avisa quando a janela é minimizada, quando volta e depois de um clique na barra de título, que tira
/// o teclado de todos os controles.
pub fn seguir_a_janela(janela: isize, ao_minimizar: impl Fn(bool) + 'static, ao_focar: impl Fn() + 'static) {
    FOCOU.set(Some(Box::new(ao_focar)));
    MINIMIZOU.set(Some(Box::new(ao_minimizar)));
    // SAFETY: chamada na thread da janela.
    unsafe { _ = SetWindowSubclass(da(janela), Some(na_janela), 1, 0) };
}

unsafe extern "system" fn na_janela(h: HWND, m: u32, w: WPARAM, l: LPARAM, _: usize, _: usize) -> LRESULT {
    if m == WM_SIZE {
        MINIMIZOU.with_borrow(|f| {
            if let Some(f) = f {
                f(w.0 == SIZE_MINIMIZED as usize);
            }
        });
    }
    // SAFETY: os argumentos são os da própria mensagem.
    let r = unsafe { DefSubclassProc(h, m, w, l) };
    // O Windows só volta daqui quando o botão é solto, com ou sem arrasto, e não avisa que ele foi solto.
    if m == WM_NCLBUTTONDOWN {
        FOCOU.with_borrow(|f| {
            if let Some(f) = f {
                f();
            }
        });
    }
    r
}

pub fn ctrl() -> bool {
    apertada(VK_CONTROL)
}

pub fn shift() -> bool {
    apertada(VK_SHIFT)
}

fn apertada(k: VIRTUAL_KEY) -> bool {
    unsafe { GetKeyState(i32::from(k.0)) < 0 }
}

/// Só na thread da janela. Guarda a posição para voltar igual.
pub fn tela_cheia(janela: isize, sim: bool) {
    let h = da(janela);
    unsafe {
        match (sim, ANTES.take()) {
            (true, None) => {
                let estilo = GetWindowLongPtrW(h, GWL_STYLE);
                let mut p = WINDOWPLACEMENT {
                    length: size_of::<WINDOWPLACEMENT>() as u32,
                    ..Default::default()
                };
                let mut m = MONITORINFO {
                    cbSize: size_of::<MONITORINFO>() as u32,
                    ..Default::default()
                };
                _ = GetWindowPlacement(h, &mut p);
                if !GetMonitorInfoW(MonitorFromWindow(h, MONITOR_DEFAULTTONEAREST), &mut m).as_bool() {
                    return;
                }
                ANTES.set(Some((estilo, p)));
                SetWindowLongPtrW(h, GWL_STYLE, estilo & !((WS_OVERLAPPEDWINDOW | WS_MAXIMIZE).0 as isize));
                let RECT {
                    left,
                    top,
                    right,
                    bottom,
                } = m.rcMonitor;
                _ = SetWindowPos(
                    h,
                    Some(HWND_TOP),
                    left,
                    top,
                    right - left,
                    bottom - top,
                    SWP_FRAMECHANGED,
                );
            }
            (false, Some((estilo, p))) => {
                SetWindowLongPtrW(h, GWL_STYLE, estilo);
                _ = SetWindowPlacement(h, &p);
                _ = SetWindowPos(
                    h,
                    None,
                    0,
                    0,
                    0,
                    0,
                    SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_FRAMECHANGED,
                );
            }
            (_, antes) => ANTES.set(antes),
        }
    }
}

/// Na apresentação, a tela não apaga.
pub fn manter_acesa(sim: bool) {
    let como = if sim {
        ES_CONTINUOUS | ES_DISPLAY_REQUIRED
    } else {
        ES_CONTINUOUS
    };
    unsafe { _ = SetThreadExecutionState(como) };
}

/// Daqui em diante, esta thread só usa o disco e o processador que ninguém mais quer.
pub fn em_segundo_plano() {
    unsafe { _ = SetThreadPriority(GetCurrentThread(), THREAD_MODE_BACKGROUND_BEGIN) };
}

/// Bloqueia até o usuário escolher; chame fora da thread da janela.
pub fn escolher(janela: isize, pasta: bool) -> Option<PathBuf> {
    // SAFETY: a thread é própria desta escolha e inicia o COM antes de usá-lo.
    unsafe {
        _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let d: IFileOpenDialog = CoCreateInstance(&FileOpenDialog, None, CLSCTX_ALL).ok()?;
        let extensoes: Vec<String> = nucleo::decod::EXTENSOES.iter().map(|e| format!("*.{}", e.0)).collect();
        let extensoes = HSTRING::from(extensoes.join(";"));
        if pasta {
            d.SetOptions(d.GetOptions().ok()? | FOS_PICKFOLDERS | FOS_FORCEFILESYSTEM)
                .ok()?;
        } else {
            let tipo = |nome, padrao| Common::COMDLG_FILTERSPEC {
                pszName: nome,
                pszSpec: padrao,
            };
            d.SetFileTypes(&[
                tipo(w!("Fotos"), PCWSTR(extensoes.as_ptr())),
                tipo(w!("Todos os arquivos"), w!("*.*")),
            ])
            .ok()?;
        }
        d.Show(Some(da(janela))).ok()?;
        let nome = d.GetResult().ok()?.GetDisplayName(SIGDN_FILESYSPATH).ok()?;
        let caminho = nome.to_string().ok().map(PathBuf::from);
        CoTaskMemFree(Some(nome.0 as _));
        caminho
    }
}

/// O "Salvar como" do Windows, na pasta da foto. `tipos` são o nome e as extensões; o primeiro já vem escolhido.
pub fn escolher_destino(janela: isize, sugestao: &Path, tipos: &[(String, Vec<String>)]) -> Option<PathBuf> {
    let textos: Vec<(HSTRING, HSTRING)> = tipos
        .iter()
        .map(|(nome, e)| {
            let e: Vec<String> = e.iter().map(|e| format!("*.{e}")).collect();
            (HSTRING::from(nome), HSTRING::from(e.join(";")))
        })
        .collect();
    let filtros: Vec<Common::COMDLG_FILTERSPEC> = textos
        .iter()
        .map(|(nome, e)| Common::COMDLG_FILTERSPEC {
            pszName: PCWSTR(nome.as_ptr()),
            pszSpec: PCWSTR(e.as_ptr()),
        })
        .collect();
    // SAFETY: a thread é própria desta escolha, e os textos vivem até o fim dela.
    unsafe {
        _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let d: IFileSaveDialog = CoCreateInstance(&FileSaveDialog, None, CLSCTX_ALL).ok()?;
        d.SetFileTypes(&filtros).ok()?;
        // Com ela, trocar o tipo troca a extensão do nome.
        d.SetDefaultExtension(&HSTRING::from(tipos.first()?.1.first()?)).ok()?;
        d.SetFileName(&HSTRING::from(sugestao.file_name()?)).ok()?;
        if let Some(p) = sugestao.parent()
            && let Ok(p) = SHCreateItemFromParsingName::<_, _, IShellItem>(&HSTRING::from(p), None)
        {
            d.SetFolder(&p).ok()?;
        }
        d.Show(Some(da(janela))).ok()?;
        let nome = d.GetResult().ok()?.GetDisplayName(SIGDN_FILESYSPATH).ok()?;
        let caminho = nome.to_string().ok().map(PathBuf::from);
        CoTaskMemFree(Some(nome.0 as _));
        caminho
    }
}

/// Como o botão de fechar da janela.
pub fn fechar(janela: isize) {
    // SAFETY: uma mensagem sem dados.
    unsafe { _ = PostMessageW(Some(da(janela)), WM_CLOSE, WPARAM(0), LPARAM(0)) };
}

/// A pasta *Imagens* do usuário.
pub fn imagens() -> Option<PathBuf> {
    // SAFETY: o Windows aloca o texto, copiado antes de ser liberado.
    unsafe {
        let t = SHGetKnownFolderPath(&FOLDERID_Pictures, KF_FLAG_DEFAULT, None).ok()?;
        let c = t.to_string().ok().map(PathBuf::from);
        CoTaskMemFree(Some(t.0 as _));
        c
    }
}

/// Move para a Lixeira. Onde não há uma, como em pastas da rede, o Windows pergunta antes de apagar de vez.
pub fn excluir(janela: isize, fotos: &[PathBuf]) -> Result<bool, String> {
    let mut lista: Vec<u16> = Vec::new();
    for f in fotos {
        lista.extend(HSTRING::from(f.as_path()).iter());
        lista.push(0);
    }
    lista.push(0);
    let mut o = SHFILEOPSTRUCTW {
        hwnd: da(janela),
        wFunc: FO_DELETE,
        pFrom: PCWSTR(lista.as_ptr()),
        fFlags: (FOF_ALLOWUNDO | FOF_NOCONFIRMATION | FOF_WANTNUKEWARNING | FOF_SILENT).0 as u16,
        ..Default::default()
    };
    match unsafe { SHFileOperationW(&mut o) } {
        0 => Ok(!o.fAnyOperationsAborted.as_bool()),
        n => Err(format!("o Windows não conseguiu excluir (código {n})")),
    }
}

/// Copia os arquivos, para colar no Explorador, em um e-mail ou em uma conversa.
pub fn copiar(janela: isize, fotos: &[PathBuf]) -> bool {
    let d = DROPFILES {
        pFiles: size_of::<DROPFILES>() as u32,
        fWide: true.into(),
        ..Default::default()
    };
    // SAFETY: a estrutura é só de números, sem espaços entre eles (`packed`).
    let mut b = unsafe { std::slice::from_raw_parts((&raw const d).cast::<u8>(), size_of::<DROPFILES>()) }.to_vec();
    for f in fotos {
        b.extend(
            HSTRING::from(f.as_path())
                .iter()
                .chain(&[0])
                .flat_map(|u| u.to_le_bytes()),
        );
    }
    b.extend([0, 0]);
    por_na_area(janela, &[(u32::from(CF_HDROP.0), b)])
}

pub fn copiar_texto(janela: isize, t: &str) -> bool {
    let b = HSTRING::from(t)
        .iter()
        .chain(&[0])
        .flat_map(|u| u.to_le_bytes())
        .collect();
    por_na_area(janela, &[(u32::from(CF_UNICODETEXT.0), b)])
}

/// Copia os pontos: em PNG, que guarda a transparência, e em mapa de bits, que todo programa aceita.
pub fn copiar_imagem(janela: isize, i: &Imagem) -> bool {
    let mut dib = Vec::with_capacity(40 + i.pixels.len());
    for v in [
        40,
        i.largura,
        i.altura,
        1 | 32 << 16,
        0,
        i.pixels.len() as u32,
        0,
        0,
        0,
        0,
    ] {
        dib.extend(v.to_le_bytes());
    }
    // De baixo para cima, sobre branco onde a foto é transparente.
    for linha in i.pixels.chunks_exact(i.largura as usize * 4).rev() {
        dib.extend(linha.as_chunks::<4>().0.iter().flat_map(|&[b, g, r, a]| {
            let v = 255 - a;
            [b + v, g + v, r + v, 255]
        }));
    }
    let mut v = vec![(u32::from(CF_DIB.0), dib)];
    if let Ok(png) = wic::codificar(i, wic::Saida::Png) {
        // SAFETY: o nome é uma constante.
        v.insert(0, (unsafe { RegisterClipboardFormatW(w!("PNG")) }, png));
    }
    por_na_area(janela, &v)
}

fn por_na_area(janela: isize, v: &[(u32, Vec<u8>)]) -> bool {
    // SAFETY: cada bloco tem o tamanho copiado para ele; depois de entregue, é da área de transferência.
    unsafe {
        if OpenClipboard(Some(da(janela))).is_err() {
            return false;
        }
        _ = EmptyClipboard();
        let mut foi = true;
        for (formato, b) in v {
            foi &= GlobalAlloc(GMEM_MOVEABLE, b.len()).is_ok_and(|m| {
                let p = GlobalLock(m).cast::<u8>();
                if !p.is_null() {
                    std::ptr::copy_nonoverlapping(b.as_ptr(), p, b.len());
                    _ = GlobalUnlock(m);
                    if SetClipboardData(*formato, Some(HANDLE(m.0))).is_ok() {
                        return true;
                    }
                }
                _ = GlobalFree(Some(m));
                false
            });
        }
        _ = CloseClipboard();
        foi
    }
}

/// O ícone do Explorador deste Windows, guardado ao lado dos dados na primeira vez.
pub fn icone_do_explorador() -> Option<Icon> {
    thread_local!(static PRONTO: OnceCell<Option<Icon>> = const { OnceCell::new() });
    PRONTO.with(|p| {
        p.get_or_init(|| {
            let arquivo = nucleo::dados::pasta().join("explorador.png");
            if !arquivo.exists() {
                let exe = PathBuf::from(std::env::var_os("windir")?).join("explorer.exe");
                nucleo::dados::gravar(&arquivo, &icone_de(&exe)?).ok()?;
            }
            // O endereço só aceita letras simples.
            let caminho = arquivo.to_str()?.replace('\\', "/");
            let uri = caminho.bytes().fold(String::from("file:///"), |mut u, b| {
                if b.is_ascii_alphanumeric() || b"/:-_.~".contains(&b) {
                    u.push(b.into());
                } else {
                    u += &format!("%{b:02X}");
                }
                u
            });
            Icon::bitmap(uri, false).ok()
        })
        .clone()
    })
}

/// Em PNG, com 32 pontos de lado.
fn icone_de(exe: &Path) -> Option<Vec<u8>> {
    let mut i = SHFILEINFOW::default();
    // SAFETY: o ícone é nosso, e é destruído depois de copiado.
    unsafe {
        let nome = HSTRING::from(exe);
        let tamanho = size_of::<SHFILEINFOW>() as u32;
        SHGetFileInfoW(
            &nome,
            Default::default(),
            Some(&mut i),
            tamanho,
            SHGFI_ICON | SHGFI_LARGEICON,
        );
        if i.hIcon.is_invalid() {
            return None;
        }
        let imagem = wic::do_icone(i.hIcon);
        _ = DestroyIcon(i.hIcon);
        wic::codificar(&imagem.ok()?, wic::Saida::Png).ok()
    }
}

/// Abre a pasta com a foto marcada.
pub fn mostrar_no_explorador(foto: &Path) {
    unsafe {
        let Ok(item) = SHParseDisplayNameSimples(foto) else {
            return;
        };
        _ = SHOpenFolderAndSelectItems(item, None, 0);
        CoTaskMemFree(Some(item.cast_const().cast()));
    }
}

#[allow(non_snake_case)]
unsafe fn SHParseDisplayNameSimples(foto: &Path) -> windows::core::Result<*mut Common::ITEMIDLIST> {
    let mut item = std::ptr::null_mut();
    unsafe { SHParseDisplayName(&HSTRING::from(foto), None, &mut item, 0, None)? };
    Ok(item)
}

pub fn abrir_com(janela: isize, foto: &Path) {
    let nome = HSTRING::from(foto);
    let i = OPENASINFO {
        pcszFile: PCWSTR(nome.as_ptr()),
        pcszClass: PCWSTR::null(),
        oaifInFlags: OAIF_EXEC | OAIF_HIDE_REGISTRATION,
    };
    unsafe { _ = SHOpenWithDialog(Some(da(janela)), &i) };
}

/// Os aplicativos padrão, nas Configurações do Windows.
pub fn abrir_padroes() {
    let pagina = if atualizacao::da_loja() {
        // SharkFotos é o `Application Id` de `loja/AppxManifest.xml`.
        "ms-settings:defaultapps?registeredAUMID=SharkApps.SharkFotos_eqa27w0sqe83g!SharkFotos"
    } else {
        "ms-settings:defaultapps?registeredAppUser=SharkFotos"
    };
    _ = executar(w!("open"), &HSTRING::from(pagina));
}

fn executar(verbo: PCWSTR, o_que: &HSTRING) -> bool {
    // Acima de 32 é sucesso.
    unsafe { ShellExecuteW(None, verbo, o_que, None, None, SW_SHOWNORMAL).0 as usize > 32 }
}

pub fn papel_de_parede(foto: &Path) -> Result<(), String> {
    unsafe {
        let d: IDesktopWallpaper = CoCreateInstance(&DesktopWallpaper, None, CLSCTX_ALL).map_err(|e| e.message())?;
        d.SetWallpaper(None, &HSTRING::from(foto)).map_err(|e| e.message())
    }
}

pub fn tela_de_bloqueio(foto: &Path) -> Result<(), String> {
    let r = StorageFile::GetFileFromPathAsync(&HSTRING::from(foto))
        .and_then(|f| f.join())
        .and_then(|f| LockScreen::SetImageFileAsync(&f))
        .and_then(|f| f.join());
    r.map_err(|e| e.message())
}

/// Oferece o app ao Windows como programa de fotos, só para este usuário. Quem escolhe o padrão é o usuário,
/// nas Configurações: o Windows não deixa um programa se escolher sozinho.
pub fn registrar() -> Result<(), String> {
    if atualizacao::da_loja() {
        return Ok(()); // os formatos estão em `loja/AppxManifest.xml`
    }
    const CLASSE: &str = r"Software\Classes\SharkFotos.Foto";
    const APP: &str = r"Software\SharkFotos\Capabilities";
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let exe = exe.display();
    por(CLASSE, "", "Foto")?;
    por(&format!(r"{CLASSE}\DefaultIcon"), "", &format!("\"{exe}\",0"))?;
    por(
        &format!(r"{CLASSE}\shell\open\command"),
        "",
        &format!("\"{exe}\" \"%1\""),
    )?;
    por(APP, "ApplicationName", "SharkFotos")?;
    por(APP, "ApplicationDescription", "Visualizador e galeria de fotos")?;
    for (e, _) in nucleo::decod::EXTENSOES {
        por(&format!(r"{APP}\FileAssociations"), &format!(".{e}"), "SharkFotos.Foto")?;
    }
    por(r"Software\RegisteredApplications", "SharkFotos", APP)?;
    unsafe { SHChangeNotify(SHCNE_ASSOCCHANGED, SHCNF_IDLIST, None, None) };
    Ok(())
}

fn por(chave: &str, nome: &str, valor: &str) -> Result<(), String> {
    let v = HSTRING::from(valor);
    let bytes = (v.len() as u32 + 1) * 2;
    let r = unsafe {
        RegSetKeyValueW(
            HKEY_CURRENT_USER,
            &HSTRING::from(chave),
            &HSTRING::from(nome),
            REG_SZ.0,
            Some(v.as_ptr().cast()),
            bytes,
        )
    };
    r.ok().map_err(|e| e.message())
}
