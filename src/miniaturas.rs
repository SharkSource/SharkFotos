//! Miniaturas da galeria: só do que está à vista, e as mais recentes na memória.
//!
//! Vêm do cache do próprio Windows, o mesmo do Explorador, que quase sempre já as tem. O que ele não conhece é
//! decodificado aqui e guardado em disco. Na memória ficam em JPEG, umas dez vezes menores que os pontos.

use crate::acervo::na_nuvem;
use crate::decod::{self, Imagem, wic};
use crate::visor::proteger;
use crate::{dados, trancar};
use std::collections::{HashMap, VecDeque, hash_map::DefaultHasher};
use std::fs;
use std::hash::{Hash, Hasher};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Condvar, Mutex, OnceLock, PoisonError};
use windows::Win32::Foundation::SIZE;
use windows::Win32::Graphics::Gdi::{
    BI_RGB, BITMAP, BITMAPINFO, BITMAPINFOHEADER, DIB_RGB_COLORS, DeleteObject, GetDC, GetDIBits, GetObjectW, HBITMAP,
    ReleaseDC,
};
use windows::Win32::UI::Shell::{IShellItemImageFactory, SHCreateItemFromParsingName, SIIGBF_THUMBNAILONLY};
use windows_core::HSTRING;

const THREADS: usize = 3;
const NA_MEMORIA: usize = 24 << 20;
/// Em disco, só das fotos que o Windows não sabe abrir.
const EM_DISCO: u64 = 100 << 20;
const QUALIDADE: f32 = 0.86;

/// Um arquivo de imagem pronto para o WinUI.
pub type Bytes = Arc<[u8]>;
type Avisar = Box<dyn FnOnce(Option<Bytes>) + Send>;

#[derive(Clone, PartialEq, Eq, Hash, Debug)]
pub struct Chave {
    pub caminho: PathBuf,
    /// Muda quando a foto é editada.
    pub modificada: i64,
    /// Maior lado, em pixels.
    pub lado: u16,
}

#[derive(Default)]
struct Guardadas {
    mapa: HashMap<Chave, (Bytes, u64)>,
    bytes: usize,
    relogio: u64,
}

impl Guardadas {
    fn pegar(&mut self, c: &Chave) -> Option<Bytes> {
        self.relogio += 1;
        let g = self.mapa.get_mut(c)?;
        g.1 = self.relogio;
        Some(Arc::clone(&g.0))
    }

    fn por(&mut self, c: Chave, b: Bytes) {
        self.relogio += 1;
        self.bytes += b.len();
        if let Some((velha, _)) = self.mapa.insert(c, (b, self.relogio)) {
            self.bytes -= velha.len();
        }
        if self.bytes > NA_MEMORIA {
            // Saem as usadas há mais tempo, até sobrar um quarto do espaço.
            let mut v: Vec<(u64, Chave)> = self.mapa.iter().map(|(c, g)| (g.1, c.clone())).collect();
            v.sort_unstable_by_key(|v| v.0);
            for (_, c) in v {
                if self.bytes <= NA_MEMORIA / 4 * 3 {
                    break;
                }
                if let Some((b, _)) = self.mapa.remove(&c) {
                    self.bytes -= b.len();
                }
            }
        }
    }
}

#[derive(Default)]
struct Fabrica {
    pedidos: Mutex<VecDeque<(u64, Chave, Avisar)>>,
    sinal: Condvar,
    guardadas: Mutex<Guardadas>,
}

fn fabrica() -> &'static Fabrica {
    static F: OnceLock<Fabrica> = OnceLock::new();
    static LIGADAS: std::sync::Once = std::sync::Once::new();
    let f = F.get_or_init(Fabrica::default);
    LIGADAS.call_once(|| {
        for _ in 0..THREADS {
            _ = std::thread::Builder::new()
                .name("miniaturas".into())
                .spawn(|| trabalhar(f));
        }
    });
    f
}

/// Desiste da miniatura ao ser descartado: rolar rápido não acumula trabalho.
pub struct Pedido(u64);

impl Drop for Pedido {
    fn drop(&mut self) {
        trancar(&fabrica().pedidos).retain(|p| p.0 != self.0);
    }
}

pub fn pronta(c: &Chave) -> Option<Bytes> {
    trancar(&fabrica().guardadas).pegar(c)
}

/// `avisar` recebe nada se a foto não abrir. Não é chamado se o pedido for descartado antes de começar.
pub fn pedir(c: Chave, avisar: impl FnOnce(Option<Bytes>) + Send + 'static) -> Pedido {
    static NUMERO: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let n = NUMERO.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let f = fabrica();
    trancar(&f.pedidos).push_back((n, c, Box::new(avisar)));
    f.sinal.notify_one();
    Pedido(n)
}

fn trabalhar(f: &Fabrica) {
    wic::iniciar_com();
    loop {
        let (_, c, avisar) = {
            let mut p = trancar(&f.pedidos);
            loop {
                match p.pop_front() {
                    Some(p) => break p,
                    None => p = f.sinal.wait(p).unwrap_or_else(PoisonError::into_inner),
                }
            }
        };
        // Pode ter ficado pronta enquanto esperava na fila.
        let b = trancar(&f.guardadas).pegar(&c).or_else(|| fazer(&c));
        if let Some(b) = &b {
            trancar(&f.guardadas).por(c, Arc::clone(b));
        }
        avisar(b);
    }
}

pub fn fazer(c: &Chave) -> Option<Bytes> {
    if let Some(i) = do_windows(&c.caminho, c.lado) {
        return codificar(&i);
    }
    // O Windows já devia ter a miniatura do que está só na nuvem; aqui, abrir a foto a baixaria.
    if fs::metadata(&c.caminho).is_ok_and(|m| na_nuvem(&m)) {
        return None;
    }
    let mut h = DefaultHasher::new();
    c.hash(&mut h);
    let arquivo = pasta().join(format!("{:016x}", h.finish()));
    if let Ok(b) = fs::read(&arquivo) {
        return Some(b.into());
    }
    let caixa = (u32::from(c.lado), u32::from(c.lado));
    let a = proteger(|| decod::abrir(&c.caminho, Some(caixa))).ok()?;
    let b = codificar(&a.imagem.orientar(a.orientacao))?;
    _ = dados::gravar(&arquivo, &b);
    Some(b)
}

/// JPEG ou, se houver transparência, PNG.
pub fn codificar(i: &Imagem) -> Option<Bytes> {
    let em = if i.opaca {
        wic::Saida::Jpeg(QUALIDADE)
    } else {
        wic::Saida::Png
    };
    wic::codificar(i, em).ok().map(Into::into)
}

fn do_windows(caminho: &Path, lado: u16) -> Option<Imagem> {
    let lado = i32::from(lado);
    // SAFETY: o texto vive durante a chamada, e a imagem é nossa: `Mapa` a libera ao sair.
    unsafe {
        let f: IShellItemImageFactory = SHCreateItemFromParsingName(&HSTRING::from(caminho), None).ok()?;
        let m = Mapa(f.GetImage(SIZE { cx: lado, cy: lado }, SIIGBF_THUMBNAILONLY).ok()?);
        m.imagem()
    }
}

struct Mapa(HBITMAP);

impl Drop for Mapa {
    fn drop(&mut self) {
        // SAFETY: a imagem foi entregue a este valor, que é o único dono.
        unsafe { _ = DeleteObject(self.0.into()) };
    }
}

impl Mapa {
    fn imagem(&self) -> Option<Imagem> {
        let mut b = BITMAP::default();
        // SAFETY: as estruturas vivem durante as chamadas e `pixels` tem o tamanho descrito no cabeçalho.
        unsafe {
            if GetObjectW(self.0.into(), size_of::<BITMAP>() as i32, Some((&raw mut b).cast())) == 0 {
                return None;
            }
            let (l, a) = (b.bmWidth, b.bmHeight.abs());
            if l <= 0 || a <= 0 {
                return None;
            }
            let mut i = BITMAPINFO {
                bmiHeader: BITMAPINFOHEADER {
                    biSize: size_of::<BITMAPINFOHEADER>() as u32,
                    biWidth: l,
                    // Negativo: de cima para baixo.
                    biHeight: -a,
                    biPlanes: 1,
                    biBitCount: 32,
                    biCompression: BI_RGB.0,
                    ..Default::default()
                },
                ..Default::default()
            };
            let mut pixels = vec![0u8; l as usize * a as usize * 4];
            let dc = GetDC(None);
            let n = GetDIBits(
                dc,
                self.0,
                0,
                a as u32,
                Some(pixels.as_mut_ptr().cast()),
                &mut i,
                DIB_RGB_COLORS,
            );
            ReleaseDC(None, dc);
            if n == 0 {
                return None;
            }
            // Sem transparência, o quarto byte vem zerado.
            if b.bmBitsPixel < 32 || pixels.as_chunks::<4>().0.iter().all(|p| p[3] == 0) {
                for p in pixels.as_chunks_mut::<4>().0 {
                    p[3] = 255;
                }
            }
            Some(Imagem::nova(l as u32, a as u32, pixels))
        }
    }
}

fn pasta() -> PathBuf {
    dados::pasta().join("miniaturas")
}

/// Apaga as mais antigas quando passam do limite.
pub fn arrumar() {
    let mut v: Vec<_> = fs::read_dir(pasta())
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| {
            let m = e.metadata().ok()?;
            Some((m.modified().ok()?, m.len(), e.path()))
        })
        .collect();
    let mut total: u64 = v.iter().map(|a| a.1).sum();
    v.sort_unstable();
    for (_, n, p) in v {
        if total <= EM_DISCO {
            break;
        }
        if fs::remove_file(p).is_ok() {
            total -= n;
        }
    }
}
