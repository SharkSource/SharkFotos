//! Desenha a foto aberta com o Direct2D, em uma thread própria.
//!
//! A thread só trabalha quando algo muda e dorme no resto do tempo: uma foto parada não gasta processador nem
//! placa de vídeo. A janela apenas deixa pedidos em `Estado` e a acorda.
//!
//! Os blocos `unsafe` são chamadas a objetos COM, que o Rust segura enquanto são usados: os ponteiros passados
//! apontam para variáveis locais, vivas até a chamada voltar. O que foge disto está explicado no lugar.

use crate::decod::{Imagem, Orientacao, Regiao};
use crate::recorte::Quadro;
use crate::trancar;
use crate::vista::{Regra, Vista};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};
use windows::Win32::Foundation::HMODULE;
use windows::Win32::Graphics::Direct2D::Common::*;
use windows::Win32::Graphics::Direct2D::*;
use windows::Win32::Graphics::Direct3D::*;
use windows::Win32::Graphics::Direct3D11::*;
use windows::Win32::Graphics::Dxgi::Common::*;
use windows::Win32::Graphics::Dxgi::*;
use windows_core::{IUnknown, Interface, Result};
use windows_numerics::Matrix3x2;

const ANIMACAO: Duration = Duration::from_millis(140);
/// Espera o zoom ou o arraste parar antes de buscar os detalhes.
const PAUSA: Duration = Duration::from_millis(90);
/// Até este tanto de pontos, os detalhes vêm da foto toda; acima, só do pedaço à vista e um pouco em volta.
const INTEIRA: f64 = 16e6;
const FOLGA: f64 = 0.5;
/// Maior lado de uma textura.
const TEXTURA: f64 = 16384.0;
const BUFFERS: u32 = 2;

/// O que a thread conta para quem a criou.
pub enum Aviso {
    /// Pronta para entregar ao `SwapChainPanel`. Vem de novo, sem nenhuma foto, se a placa de vídeo reiniciar.
    Corrente(Corrente),
    /// Zoom atual e se a foto está ajustada à janela.
    Zoom(f64, bool),
    /// Falta nitidez: este pedaço da foto, com ela toda nesta escala.
    Precisa(u64, Regiao, f64),
    Falha(String),
}

pub struct Corrente(pub IUnknown);

// SAFETY: a swapchain é entregue uma vez à thread da janela, que só a repassa ao WinUI; a DXGI aceita chamadas
// de qualquer thread.
unsafe impl Send for Corrente {}

/// A foto que está na tela.
struct Foto {
    id: u64,
    /// Tamanho no arquivo.
    natural: (u32, u32),
    orientacao: Orientacao,
    vetorial: bool,
    vista: Vista,
    /// De onde a animação partiu e quando.
    de: Option<(Vista, Instant)>,
}

impl Foto {
    fn agora(&self) -> (Vista, bool) {
        if let Some((de, quando)) = &self.de {
            let t = quando.elapsed().as_secs_f64() / ANIMACAO.as_secs_f64();
            if t < 1.0 {
                return (de.a_caminho(&self.vista, 1.0 - (1.0 - t).powi(3)), true);
            }
        }
        (self.vista, false)
    }
}

/// O que se vê do recorte.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Moldura {
    /// Só o que vai ficar.
    Nenhuma,
    Alcas,
    /// Com as linhas dos terços, enquanto uma alça é arrastada.
    Linhas,
}

#[derive(Default)]
struct Estado {
    tamanho: (u32, u32),
    escala: (f32, f32),
    foto: Option<Foto>,
    base: Option<Arc<Imagem>>,
    detalhe: Option<(u64, Regiao, Imagem)>,
    recorte: Option<(Quadro, Moldura)>,
    /// Sem contar os desenhos, que sempre enchem a janela.
    regra: Regra,
    fundo: [f32; 3],
    sujo: bool,
    /// A foto mudou: as texturas da anterior não servem mais.
    trocou: bool,
    /// Mostra só a prévia: os detalhes viriam do arquivo, sem as mudanças.
    editando: bool,
    acabou: bool,
}

impl Estado {
    fn vista(&self, foto: (u32, u32), vetorial: bool) -> Vista {
        let regra = Regra {
            aumenta: vetorial || self.regra.aumenta,
            ..self.regra
        };
        Vista::nova(foto, self.tamanho, regra)
    }
}

pub struct Tela {
    estado: Arc<(Mutex<Estado>, Condvar)>,
    desenhista: Option<JoinHandle<()>>,
}

impl Drop for Tela {
    fn drop(&mut self) {
        self.mudar(|e| e.acabou = true);
        if let Some(d) = self.desenhista.take() {
            _ = d.join();
        }
    }
}

impl Tela {
    pub fn nova(fundo: [f32; 3], avisar: impl Fn(Aviso) + Send + 'static) -> Self {
        let estado = Arc::new((
            Mutex::new(Estado {
                tamanho: (16, 16),
                escala: (1.0, 1.0),
                fundo,
                ..Default::default()
            }),
            Condvar::new(),
        ));
        let dela = Arc::clone(&estado);
        let desenhista = std::thread::Builder::new()
            .name("desenho".into())
            .spawn(move || desenhar_sempre(&dela, &avisar))
            .ok();
        Self { estado, desenhista }
    }

    fn mudar<T>(&self, f: impl FnOnce(&mut Estado) -> T) -> T {
        let mut e = trancar(&self.estado.0);
        let r = f(&mut e);
        e.sujo = true;
        self.estado.1.notify_one();
        r
    }

    fn na_foto(&self, f: impl FnOnce(&mut Foto)) {
        self.mudar(|e| {
            if let Some(foto) = &mut e.foto {
                f(foto);
            }
        });
    }

    /// Em pixels, e a escala do monitor.
    pub fn redimensionar(&self, tamanho: (u32, u32), escala: (f32, f32)) {
        self.mudar(|e| {
            e.tamanho = (tamanho.0.max(1), tamanho.1.max(1));
            e.escala = escala;
            if let Some(f) = &mut e.foto {
                f.vista.redimensionar(e.tamanho);
                f.de = None;
            }
        });
    }

    pub fn tamanho(&self) -> (u32, u32) {
        trancar(&self.estado.0).tamanho
    }

    pub fn fundo(&self, cor: [f32; 3]) {
        self.mudar(|e| e.fundo = cor);
    }

    pub fn mostrar(&self, id: u64, imagem: Arc<Imagem>, natural: (u32, u32), o: Orientacao, vetorial: bool) {
        self.mudar(|e| {
            let vista = e.vista(o.tamanho(natural), vetorial);
            e.foto = Some(Foto {
                id,
                natural,
                orientacao: o,
                vetorial,
                vista,
                de: None,
            });
            e.base = Some(imagem);
            e.detalhe = None;
            e.recorte = None;
            e.trocou = true;
        });
    }

    /// Outra imagem da mesma foto: o próximo quadro de uma animação ou a prévia de uma edição.
    pub fn trocar(&self, id: u64, imagem: Arc<Imagem>) {
        self.mudar(|e| {
            if e.foto.as_ref().is_some_and(|f| f.id == id) {
                e.base = Some(imagem);
            }
        });
    }

    /// Outra imagem que pode ter virado a foto, como a prévia de uma edição. O zoom só se perde se ela mudar
    /// de forma.
    pub fn por_base(&self, id: u64, imagem: Arc<Imagem>, natural: (u32, u32), o: Orientacao) {
        self.mudar(|e| {
            let Some(vetorial) = e.foto.as_ref().filter(|f| f.id == id).map(|f| f.vetorial) else {
                return;
            };
            let vista = e.vista(o.tamanho(natural), vetorial);
            let Some(f) = &mut e.foto else { return };
            if f.orientacao.tamanho(f.natural) != o.tamanho(natural) {
                f.vista = vista;
                f.de = None;
            }
            (f.natural, f.orientacao) = (natural, o);
            e.base = Some(imagem);
        });
    }

    pub fn detalhar(&self, id: u64, regiao: Regiao, imagem: Imagem) {
        self.mudar(|e| {
            if !e.editando && e.foto.as_ref().is_some_and(|f| f.id == id) {
                e.detalhe = Some((id, regiao, imagem));
            }
        });
    }

    pub fn limpar(&self) {
        self.mudar(|e| {
            e.foto = None;
            e.base = None;
            e.detalhe = None;
            e.recorte = None;
            e.trocou = true;
        });
    }

    fn animar(&self, f: impl FnOnce(&mut Vista)) {
        self.na_foto(|foto| {
            let agora = foto.agora().0;
            f(&mut foto.vista);
            foto.de = (agora != foto.vista).then(|| (agora, Instant::now()));
        });
    }

    /// Multiplica o zoom, com o ponto da janela, em pixels, parado.
    pub fn ampliar(&self, fator: f64, ponto: Option<(f64, f64)>) {
        self.animar(|v| v.ampliar(v.zoom * fator, ponto));
    }

    pub fn ajustar(&self) {
        self.animar(Vista::ajustar);
    }

    /// Alterna entre a foto inteira e o tamanho real, ou o dobro do ajuste nas fotos pequenas.
    pub fn alternar(&self, ponto: Option<(f64, f64)>) {
        self.animar(|v| {
            if v.ajustada() {
                v.ampliar((v.zoom * 2.0).max(1.0), ponto);
            } else {
                v.ajustar();
            }
        });
    }

    pub fn tamanho_real(&self) {
        self.animar(|v| v.ampliar(1.0, None));
    }

    pub fn arrastar(&self, dx: f64, dy: f64) {
        self.na_foto(|f| {
            f.vista.arrastar(dx, dy);
            f.de = None;
        });
    }

    pub fn orientar(&self, o: Orientacao) {
        self.mudar(|e| {
            let vista = e.foto.as_ref().map(|f| e.vista(o.tamanho(f.natural), f.vetorial));
            if let (Some(f), Some(vista)) = (&mut e.foto, vista) {
                f.orientacao = o;
                f.vista = vista;
                f.de = None;
            }
        });
    }

    pub fn editar(&self, sim: bool) {
        self.mudar(|e| {
            e.editando = sim;
            e.detalhe = None;
        });
    }

    /// Vale para a foto de agora e para as próximas.
    pub fn regrar(&self, regra: Regra) {
        self.mudar(|e| {
            e.regra = regra;
            if let Some(f) = &mut e.foto {
                let aumenta = f.vetorial || regra.aumenta;
                f.vista.regrar(Regra { aumenta, ..regra });
                f.de = None;
            }
        });
    }

    pub fn vista(&self) -> Option<Vista> {
        trancar(&self.estado.0).foto.as_ref().map(|f| f.vista)
    }

    /// O quadro do recorte, em pontos da foto em pé.
    pub fn recorte(&self, q: Option<Quadro>, m: Moldura) {
        self.mudar(|e| e.recorte = q.map(|q| (q, m)));
    }
}

struct Textura {
    mapa: ID2D1Bitmap1,
    tamanho: (u32, u32),
}

struct Grafico {
    corrente: IDXGISwapChain2,
    contexto: ID2D1DeviceContext,
    pincel: ID2D1SolidColorBrush,
    dxgi: IDXGIDevice3,
    tamanho: (u32, u32),
    escala: (f32, f32),
    alvo: Option<ID2D1Bitmap1>,
}

/// O que será desenhado, copiado do estado para não segurar a janela enquanto a placa trabalha.
struct Cena {
    tamanho: (u32, u32),
    escala: (f32, f32),
    fundo: [f32; 3],
    foto: Option<(Vista, Orientacao, (u32, u32), bool)>,
    recorte: Option<(Quadro, Moldura)>,
    animando: bool,
}

fn desenhar_sempre(estado: &(Mutex<Estado>, Condvar), avisar: &dyn Fn(Aviso)) {
    // Uma placa que reinicia volta logo; várias falhas seguidas não valem insistir.
    let mut falhas = 0;
    while falhas < 4 {
        let quando = Instant::now();
        match Grafico::novo().and_then(|mut g| {
            avisar(Aviso::Corrente(Corrente(g.corrente.cast()?)));
            trabalhar(&mut g, estado, avisar)
        }) {
            Ok(()) => return,
            Err(e) => {
                falhas = if quando.elapsed() > Duration::from_secs(60) {
                    1
                } else {
                    falhas + 1
                };
                if falhas == 4 {
                    avisar(Aviso::Falha(e.message()));
                }
                trancar(&estado.0).foto = None;
                std::thread::sleep(Duration::from_millis(300));
            }
        }
    }
}

fn esperar<'a>(c: &Condvar, e: MutexGuard<'a, Estado>, prazo: Option<Duration>) -> MutexGuard<'a, Estado> {
    match prazo {
        Some(p) => c.wait_timeout(e, p).unwrap_or_else(PoisonError::into_inner).0,
        None => c.wait(e).unwrap_or_else(PoisonError::into_inner),
    }
}

fn trabalhar(g: &mut Grafico, (estado, sinal): &(Mutex<Estado>, Condvar), avisar: &dyn Fn(Aviso)) -> Result<()> {
    let mut base: Option<Textura> = None;
    let mut detalhe: Option<(Regiao, Textura)> = None;
    let mut animando = false;
    let mut zoom = None;
    // O que já foi pedido, e quando conferir se falta nitidez.
    let mut pedido: Option<(Regiao, f64)> = None;
    let mut conferir: Option<Instant> = None;
    loop {
        let mut e = trancar(estado);
        while !e.sujo && !e.acabou && !animando {
            match conferir {
                Some(q) if q <= Instant::now() => break,
                q => e = esperar(sinal, e, q.map(|q| q - Instant::now())),
            }
        }
        if e.acabou {
            return Ok(());
        }
        if !e.sujo && !animando {
            conferir = None;
            let falta = match (&e.foto, &base) {
                (Some(f), Some(b)) if !e.editando => falta(f, b, detalhe.as_ref()).map(|p| (f.id, p)),
                _ => None,
            };
            drop(e);
            match falta {
                Some((id, p)) if pedido != Some(p) => {
                    pedido = Some(p);
                    avisar(Aviso::Precisa(id, p.0, p.1));
                }
                _ => {}
            }
            continue;
        }
        e.sujo = false;
        if std::mem::take(&mut e.trocou) {
            detalhe = None;
            pedido = None;
            if e.foto.is_none() {
                base = None;
            }
        }
        let (nova_base, novo_detalhe) = (e.base.take(), e.detalhe.take());
        let foto = e
            .foto
            .as_ref()
            .map(|f| (f.agora(), f.orientacao, f.natural, f.vetorial));
        animando = foto.is_some_and(|f| f.0.1);
        let cena = Cena {
            tamanho: e.tamanho,
            escala: e.escala,
            fundo: e.fundo,
            foto: foto.map(|((v, _), o, n, vetorial)| (v, o, n, vetorial)),
            recorte: e.recorte,
            animando,
        };
        let editando = e.editando;
        let final_ = e.foto.as_ref().map(|f| (f.vista.zoom, f.vista.ajustada()));
        drop(e);

        if let Some(i) = nova_base {
            // Um quadro novo, ou uma edição, não combina com os detalhes do anterior.
            detalhe = None;
            pedido = None;
            match &base {
                Some(b) if b.tamanho == (i.largura, i.altura) => unsafe {
                    // SAFETY: `pixels` tem `altura` linhas de `largura * 4` bytes, o tamanho da textura.
                    b.mapa.CopyFromMemory(None, i.pixels.as_ptr().cast(), i.largura * 4)?;
                },
                _ => {
                    // A antiga sai antes, para as duas não ocuparem a memória juntas.
                    drop(base.take());
                    base = Some(g.textura(&i)?);
                }
            }
        }
        if let Some((_, r, i)) = novo_detalhe {
            drop(detalhe.take());
            detalhe = Some((r, g.textura(&i)?));
        }
        // Com a imagem de base já nítida, os detalhes só ocupariam memória.
        let basta = match (&foto, &final_, &base) {
            (Some(f), Some((zoom, _)), Some(b)) => *zoom <= nitidez(b, f.2) * 1.02,
            _ => false,
        };
        if (editando || basta && !animando) && detalhe.is_some() {
            detalhe = None;
            pedido = None;
            unsafe { g.dxgi.Trim() };
        }
        g.desenhar(&cena, base.as_ref(), detalhe.as_ref())?;
        if final_ != zoom
            && let Some((z, ajustada)) = final_
        {
            avisar(Aviso::Zoom(z, ajustada));
        }
        zoom = final_;
        conferir = foto.map(|_| Instant::now() + PAUSA);
    }
}

/// Pontos da imagem por ponto da foto.
fn nitidez(base: &Textura, natural: (u32, u32)) -> f64 {
    f64::from(base.tamanho.0) / f64::from(natural.0)
}

/// O pedaço que precisa ser lido de novo, em maior escala, para a foto ampliada ficar nítida.
fn falta(f: &Foto, base: &Textura, detalhe: Option<&(Regiao, Textura)>) -> Option<(Regiao, f64)> {
    let natural = (f64::from(f.natural.0), f64::from(f.natural.1));
    let tem = nitidez(base, f.natural);
    // Um desenho pode crescer; uma foto não tem mais pontos que os dela.
    let maxima = if f.vetorial { 32.0 } else { 1.0 };
    if f.vista.zoom <= tem * 1.02 || tem >= maxima {
        return None;
    }
    let mut escala = 1.0;
    while escala < f.vista.zoom && escala < maxima {
        escala *= 2.0;
    }
    while escala / 2.0 >= f.vista.zoom {
        escala /= 2.0;
    }
    let regiao = |folga: f64| {
        let (x1, y1, x2, y2) = f.vista.a_vista(folga);
        let a = f.orientacao.ponto_no_arquivo((x1, y1), natural);
        let b = f.orientacao.ponto_no_arquivo((x2, y2), natural);
        let (x, y) = (a.0.min(b.0).floor().max(0.0), a.1.min(b.1).floor().max(0.0));
        Regiao {
            x: x as u32,
            y: y as u32,
            largura: (a.0.max(b.0).ceil().min(natural.0) - x).max(1.0) as u32,
            altura: (a.1.max(b.1).ceil().min(natural.1) - y).max(1.0) as u32,
        }
    };
    if let Some((r, t)) = detalhe {
        let dela = f64::from(t.tamanho.0) / f64::from(r.largura);
        if r.contem(&regiao(0.0)) && dela >= escala * 0.98 {
            return None;
        }
    }
    let toda = (natural.0 * escala, natural.1 * escala);
    if toda.0 * toda.1 <= INTEIRA && toda.0.max(toda.1) <= TEXTURA {
        return Some((Regiao::inteira(f.natural), escala));
    }
    let mut r = regiao(FOLGA);
    let maior = (TEXTURA / escala) as u32 - 2;
    (r.largura, r.altura) = (r.largura.min(maior), r.altura.min(maior));
    Some((r, escala))
}

impl Grafico {
    fn novo() -> Result<Self> {
        unsafe {
            let mut d3d = None;
            // Sem uma placa que sirva, o Windows desenha pelo processador.
            for tipo in [D3D_DRIVER_TYPE_HARDWARE, D3D_DRIVER_TYPE_WARP] {
                let r = D3D11CreateDevice(
                    None,
                    tipo,
                    HMODULE::default(),
                    D3D11_CREATE_DEVICE_BGRA_SUPPORT | D3D11_CREATE_DEVICE_SINGLETHREADED,
                    Some(&[D3D_FEATURE_LEVEL_11_1, D3D_FEATURE_LEVEL_11_0]),
                    D3D11_SDK_VERSION,
                    Some(&mut d3d),
                    None,
                    None,
                );
                if r.is_ok() {
                    break;
                }
            }
            let d3d: ID3D11Device = d3d.ok_or_else(windows_core::Error::from_thread)?;
            let dxgi: IDXGIDevice3 = d3d.cast()?;
            dxgi.SetMaximumFrameLatency(1)?;
            let fabrica: IDXGIFactory2 = dxgi.GetAdapter()?.GetParent()?;
            let corrente = fabrica.CreateSwapChainForComposition(
                &d3d,
                &DXGI_SWAP_CHAIN_DESC1 {
                    Width: 16,
                    Height: 16,
                    Format: DXGI_FORMAT_B8G8R8A8_UNORM,
                    SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
                    BufferUsage: DXGI_USAGE_RENDER_TARGET_OUTPUT,
                    BufferCount: BUFFERS,
                    Scaling: DXGI_SCALING_STRETCH,
                    SwapEffect: DXGI_SWAP_EFFECT_FLIP_SEQUENTIAL,
                    AlphaMode: DXGI_ALPHA_MODE_IGNORE,
                    ..Default::default()
                },
                None,
            )?;
            let d2d: ID2D1Factory1 = D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)?;
            let contexto = d2d
                .CreateDevice(&dxgi)?
                .CreateDeviceContext(D2D1_DEVICE_CONTEXT_OPTIONS_NONE)?;
            contexto.SetUnitMode(D2D1_UNIT_MODE_PIXELS);
            let pincel = contexto.CreateSolidColorBrush(&cor([0.0; 3], 1.0), None)?;
            Ok(Self {
                corrente: corrente.cast()?,
                contexto,
                pincel,
                dxgi,
                tamanho: (16, 16),
                escala: (0.0, 0.0),
                alvo: None,
            })
        }
    }

    fn textura(&self, i: &Imagem) -> Result<Textura> {
        let p = D2D1_BITMAP_PROPERTIES1 {
            pixelFormat: FORMATO,
            dpiX: 96.0,
            dpiY: 96.0,
            ..Default::default()
        };
        let t = D2D_SIZE_U {
            width: i.largura,
            height: i.altura,
        };
        // SAFETY: `pixels` tem `altura` linhas de `largura * 4` bytes.
        let mapa = unsafe {
            self.contexto
                .CreateBitmap(t, Some(i.pixels.as_ptr().cast()), i.largura * 4, &p)?
        };
        Ok(Textura {
            mapa,
            tamanho: (i.largura, i.altura),
        })
    }

    fn redimensionar(&mut self, tamanho: (u32, u32), escala: (f32, f32)) -> Result<()> {
        unsafe {
            if self.tamanho != tamanho {
                self.contexto.SetTarget(None);
                self.alvo = None;
                self.corrente.ResizeBuffers(
                    BUFFERS,
                    tamanho.0,
                    tamanho.1,
                    DXGI_FORMAT_UNKNOWN,
                    DXGI_SWAP_CHAIN_FLAG(0),
                )?;
                self.tamanho = tamanho;
            }
            if self.escala != escala {
                // O painel mede em pontos lógicos; a imagem já vem em pixels reais.
                self.corrente.SetMatrixTransform(&DXGI_MATRIX_3X2_F {
                    _11: 1.0 / escala.0,
                    _22: 1.0 / escala.1,
                    ..Default::default()
                })?;
                self.escala = escala;
            }
            if self.alvo.is_none() {
                let fundo: IDXGISurface = self.corrente.GetBuffer(0)?;
                let p = D2D1_BITMAP_PROPERTIES1 {
                    pixelFormat: D2D1_PIXEL_FORMAT {
                        format: DXGI_FORMAT_B8G8R8A8_UNORM,
                        alphaMode: D2D1_ALPHA_MODE_IGNORE,
                    },
                    dpiX: 96.0,
                    dpiY: 96.0,
                    bitmapOptions: D2D1_BITMAP_OPTIONS_TARGET | D2D1_BITMAP_OPTIONS_CANNOT_DRAW,
                    ..Default::default()
                };
                let alvo = self.contexto.CreateBitmapFromDxgiSurface(&fundo, Some(&p))?;
                self.contexto.SetTarget(&alvo);
                self.alvo = Some(alvo);
            }
        }
        Ok(())
    }

    fn desenhar(&mut self, c: &Cena, base: Option<&Textura>, detalhe: Option<&(Regiao, Textura)>) -> Result<()> {
        self.redimensionar(c.tamanho, c.escala)?;
        unsafe {
            self.contexto.BeginDraw();
            self.contexto.SetTransform(&Matrix3x2::identity());
            self.contexto.Clear(Some(&cor(c.fundo, 1.0)));
            if let (Some((vista, o, natural, vetorial)), Some(base)) = (c.foto, base) {
                self.camada(&vista, o, natural, Regiao::inteira(natural), base, c.animando, vetorial);
                if let Some((r, t)) = detalhe {
                    self.camada(&vista, o, natural, *r, t, c.animando, vetorial);
                }
                if let Some((q, moldura)) = c.recorte {
                    self.quadro(&vista, q, moldura, c);
                }
            }
            self.contexto.EndDraw(None, None)?;
            self.corrente.Present(1, DXGI_PRESENT(0)).ok()
        }
    }

    /// Um pedaço da foto, no lugar dele. A orientação é aplicada pela placa, sem girar os pontos antes.
    #[allow(clippy::too_many_arguments)]
    unsafe fn camada(
        &self,
        v: &Vista,
        o: Orientacao,
        natural: (u32, u32),
        r: Regiao,
        t: &Textura,
        animando: bool,
        vetorial: bool,
    ) {
        let n = (f64::from(natural.0), f64::from(natural.1));
        let mut zoom = (v.zoom, v.zoom);
        let mut origem = v.origem();
        // Pixels da tela por ponto da textura.
        let razao = v.zoom * f64::from(r.largura) / f64::from(t.tamanho.0);
        let toda = (r.largura, r.altura) == natural;
        let em_pe = o.tamanho(t.tamanho);
        let (l, a) = (v.foto.0 * v.zoom, v.foto.1 * v.zoom);
        let exata = toda && !animando && (l - f64::from(em_pe.0)).abs() < 1.0 && (a - f64::from(em_pe.1)).abs() < 1.0;
        if exata {
            // Lida já no tamanho da tela: ponto a ponto, sem interpolar.
            zoom = (f64::from(em_pe.0) / v.foto.0, f64::from(em_pe.1) / v.foto.1);
        }
        if !animando {
            origem = (origem.0.round(), origem.1.round());
        }
        let modo = if exata || (razao >= 4.0 && !vetorial) {
            // Bem de perto, os pontos aparecem como são.
            D2D1_INTERPOLATION_MODE_NEAREST_NEIGHBOR
        } else if animando {
            D2D1_INTERPOLATION_MODE_LINEAR
        } else {
            D2D1_INTERPOLATION_MODE_HIGH_QUALITY_CUBIC
        };
        // A transformação sai de três pontos: o canto e um passo em cada eixo.
        let na_janela = |p: (f64, f64)| {
            let p = o.ponto(p, n);
            (p.0 * zoom.0 + origem.0, p.1 * zoom.1 + origem.1)
        };
        let (c, x, y) = (na_janela((0.0, 0.0)), na_janela((1.0, 0.0)), na_janela((0.0, 1.0)));
        let m = Matrix3x2 {
            m11: (x.0 - c.0) as f32,
            m12: (x.1 - c.1) as f32,
            m21: (y.0 - c.0) as f32,
            m22: (y.1 - c.1) as f32,
            m31: c.0 as f32,
            m32: c.1 as f32,
        };
        let onde = D2D_RECT_F {
            left: r.x as f32,
            top: r.y as f32,
            right: (r.x + r.largura) as f32,
            bottom: (r.y + r.altura) as f32,
        };
        unsafe {
            self.contexto.SetTransform(&m);
            self.contexto.DrawBitmap(&t.mapa, Some(&onde), 1.0, modo, None, None);
            self.contexto.SetTransform(&Matrix3x2::identity());
        }
    }

    /// Escurece o que fica fora do recorte e desenha a borda, os terços e as alças.
    unsafe fn quadro(&self, v: &Vista, q: Quadro, m: Moldura, c: &Cena) {
        let o = v.origem();
        let em = |x: f64, y: f64| ((x * v.zoom + o.0).round() as f32, (y * v.zoom + o.1).round() as f32);
        let ((x1, y1), (x2, y2)) = (em(q.x, q.y), em(q.x + q.largura, q.y + q.altura));
        let (l, a) = (c.tamanho.0 as f32, c.tamanho.1 as f32);
        let e = c.escala.0;
        let pintar = |x1: f32, y1: f32, x2: f32, y2: f32| unsafe {
            let r = D2D_RECT_F {
                left: x1,
                top: y1,
                right: x2,
                bottom: y2,
            };
            self.contexto.FillRectangle(&r, &self.pincel);
        };
        unsafe {
            let so_a_foto = m == Moldura::Nenhuma;
            self.pincel.SetColor(&cor(c.fundo, if so_a_foto { 1.0 } else { 0.72 }));
            pintar(0.0, 0.0, l, y1);
            pintar(0.0, y2, l, a);
            pintar(0.0, y1, x1, y2);
            pintar(x2, y1, l, y2);
            if so_a_foto {
                return;
            }
            if m == Moldura::Linhas {
                self.pincel.SetColor(&cor([1.0; 3], 0.45));
                for i in 1..3 {
                    let (x, y) = (x1 + (x2 - x1) * i as f32 / 3.0, y1 + (y2 - y1) * i as f32 / 3.0);
                    pintar(x, y1, x + e, y2);
                    pintar(x1, y, x2, y + e);
                }
            }
            // Brancas no tema escuro e pretas no claro, onde as brancas sumiriam.
            let das_alcas = if c.fundo[1] > 0.5 { [0.1; 3] } else { [1.0; 3] };
            self.pincel.SetColor(&cor(das_alcas, 1.0));
            // Tudo por fora do quadro, que fica livre para a foto. Ampliada, ela pode passar da janela: as alças
            // param na beira.
            pintar(x1 - e, y1 - e, x2 + e, y1);
            pintar(x1 - e, y2, x2 + e, y2 + e);
            pintar(x1 - e, y1, x1, y2);
            pintar(x2, y1, x2 + e, y2);
            let (g, n) = (6.0 * e, 32.0 * e);
            let (x1, x2) = (x1.max(g), x2.min(l - g));
            let (y1, y2) = (y1.max(g), y2.min(a - g));
            let alca = |x: f32, y: f32, l: f32, a: f32| {
                let r = D2D1_ROUNDED_RECT {
                    rect: D2D_RECT_F {
                        left: x,
                        top: y,
                        right: x + l,
                        bottom: y + a,
                    },
                    radiusX: 2.0 * e,
                    radiusY: 2.0 * e,
                };
                self.contexto.FillRoundedRectangle(&r, &self.pincel);
            };
            for (x, dentro) in [(x1 - g, x1 - g), (x2, x2 + g - n)] {
                for (y, abaixo) in [(y1 - g, y1 - g), (y2, y2 + g - n)] {
                    alca(dentro, y, n, g);
                    alca(x, abaixo, g, n);
                }
                alca(x, (y1 + y2 - n) / 2.0, g, n);
            }
            for y in [y1 - g, y2] {
                alca((x1 + x2 - n) / 2.0, y, n, g);
            }
        }
    }
}

const FORMATO: D2D1_PIXEL_FORMAT = D2D1_PIXEL_FORMAT {
    format: DXGI_FORMAT_B8G8R8A8_UNORM,
    alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
};

fn cor([r, g, b]: [f32; 3], a: f32) -> D2D1_COLOR_F {
    D2D1_COLOR_F { r, g, b, a }
}
