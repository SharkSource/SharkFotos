//! O decodificador e o codificador de imagens do Windows.
//!
//! Os blocos `unsafe` são chamadas a objetos COM, que o Rust segura enquanto são usados: os ponteiros passados
//! apontam para variáveis locais, vivas até a chamada voltar. O que foge disto está explicado no lugar.

use super::{Aberta, Falha, Imagem, Orientacao, Pedido, Resultado, Tipo, conferir, formato};
use std::path::Path;
use std::ptr::null;
use windows::Win32::Foundation::{GENERIC_READ, GENERIC_WRITE};
use windows::Win32::Graphics::Imaging::*;
use windows::Win32::System::Com::StructuredStorage::{IPropertyBag2, PROPBAG2, PROPVARIANT};
use windows::Win32::System::Com::{
    CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx, IStream, STATFLAG_NONAME, STATSTG,
    STREAM_SEEK_SET,
};
use windows::Win32::System::Variant::VARIANT;
use windows::Win32::UI::Shell::SHCreateMemStream;
use windows::Win32::UI::WindowsAndMessaging::HICON;
use windows_core::{GUID, HSTRING, Interface, PWSTR, Result, w};

/// Para as threads deste app; na da janela, que já tem o COM em outro modo, não muda nada.
pub fn iniciar_com() {
    unsafe { _ = CoInitializeEx(None, COINIT_MULTITHREADED) };
}

pub fn fabrica() -> Result<IWICImagingFactory> {
    unsafe { CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER) }
}

/// Quantas páginas ou quadros o Windows vê no arquivo.
pub fn quadros(caminho: &Path) -> Option<u32> {
    iniciar_com();
    unsafe {
        let nome = HSTRING::from(caminho);
        let d = fabrica()
            .ok()?
            .CreateDecoderFromFilename(&nome, None, GENERIC_READ, WICDecodeMetadataCacheOnDemand);
        d.ok()?.GetFrameCount().ok()
    }
}

pub(super) fn ler(caminho: &Path, p: Pedido, tipo: Tipo) -> Resultado<Aberta> {
    iniciar_com();
    let abrir = || unsafe {
        let f = fabrica()?;
        let d = f.CreateDecoderFromFilename(
            &HSTRING::from(caminho),
            None,
            GENERIC_READ,
            WICDecodeMetadataCacheOnDemand,
        )?;
        Ok((f, d))
    };
    let (f, d) = abrir().map_err(explicar)?;
    decodificar(&f, &d, p, tipo, None)
}

/// `giro` vale quando a própria imagem não diz como girar.
pub(super) fn ler_bytes(b: &[u8], p: Pedido, tipo: Tipo, giro: Option<Orientacao>) -> Resultado<Aberta> {
    iniciar_com();
    let abrir = || unsafe {
        let f = fabrica()?;
        let s = f.CreateStream()?;
        // SAFETY: o WIC lê direto de `b`, que vive mais que o fluxo e o decodificador.
        s.InitializeFromMemory(b)?;
        let d = f.CreateDecoderFromStream(&s, null(), WICDecodeMetadataCacheOnDemand)?;
        Ok((f, d))
    };
    let (f, d) = abrir().map_err(explicar)?;
    decodificar(&f, &d, p, tipo, giro)
}

fn explicar(e: windows_core::Error) -> Falha {
    // 0x8007xxxx são os erros comuns de arquivo; o resto é do próprio WIC.
    if e.code().0 as u32 >> 16 == 0x8007 {
        Falha::Leitura(e.message())
    } else {
        formato(e.message())
    }
}

fn decodificar(
    f: &IWICImagingFactory,
    d: &IWICBitmapDecoder,
    p: Pedido,
    tipo: Tipo,
    giro: Option<Orientacao>,
) -> Resultado<Aberta> {
    let quadro = maior_quadro(d, tipo).map_err(explicar)?;
    let natural = tamanho(&quadro).map_err(explicar)?;
    conferir(natural.0, natural.1)?;
    let orientacao = orientacao(&quadro, tipo).or(giro).unwrap_or_default();
    let (inteira, regiao) = p.medir(natural, orientacao);
    let ler = || unsafe {
        let mut fonte: IWICBitmapSource = quadro.cast()?;
        let formato = fonte.GetPixelFormat()?;
        let cor = contexto_de_cor(f, &quadro)?;
        // Estes não têm transparência, e reduzi-los primeiro deixa o próprio JPEG pular o trabalho. Os outros
        // são convertidos antes, para a cor escondida sob a transparência não vazar nas bordas.
        let direto = [
            GUID_WICPixelFormat24bppBGR,
            GUID_WICPixelFormat24bppRGB,
            GUID_WICPixelFormat8bppGray,
            GUID_WICPixelFormat32bppBGR,
            GUID_WICPixelFormat32bppCMYK,
            GUID_WICPixelFormat48bppRGB,
        ]
        .contains(&formato);
        if !direto {
            fonte = converter(f, &fonte, cor.as_ref())?;
        }
        if inteira != natural {
            let e = f.CreateBitmapScaler()?;
            e.Initialize(&fonte, inteira.0, inteira.1, WICBitmapInterpolationModeFant)?;
            fonte = e.cast()?;
        }
        if (regiao.largura, regiao.altura) != inteira {
            let c = f.CreateBitmapClipper()?;
            let r = WICRect {
                X: regiao.x as i32,
                Y: regiao.y as i32,
                Width: regiao.largura as i32,
                Height: regiao.altura as i32,
            };
            c.Initialize(&fonte, &r)?;
            fonte = c.cast()?;
        }
        if direto {
            fonte = converter(f, &fonte, cor.as_ref())?;
        }
        copiar(&fonte)
    };
    Ok(Aberta {
        imagem: ler().map_err(explicar)?,
        natural,
        orientacao,
        tipo,
        vetorial: false,
    })
}

fn tamanho(f: &IWICBitmapSource) -> Result<(u32, u32)> {
    let (mut l, mut a) = (0, 0);
    unsafe { f.GetSize(&mut l, &mut a)? };
    Ok((l, a))
}

pub(super) fn copiar(fonte: &IWICBitmapSource) -> Result<Imagem> {
    let (l, a) = tamanho(fonte)?;
    let mut pixels = vec![0; l as usize * a as usize * 4];
    unsafe { fonte.CopyPixels(null(), l * 4, &mut pixels)? };
    Ok(Imagem::nova(l, a, pixels))
}

/// A imagem de um ícone do Windows, que continua de quem chamou.
///
/// # Safety
/// O ícone precisa existir.
pub unsafe fn do_icone(i: HICON) -> Result<Imagem> {
    iniciar_com();
    unsafe {
        let f = fabrica()?;
        copiar(&converter(&f, &f.CreateBitmapFromHICON(i)?.cast()?, None)?)
    }
}

/// Um ícone traz vários tamanhos; nos demais, o primeiro quadro é a foto.
fn maior_quadro(d: &IWICBitmapDecoder, tipo: Tipo) -> Result<IWICBitmapFrameDecode> {
    let primeiro = unsafe { d.GetFrame(0)? };
    if tipo != Tipo::Icone {
        return Ok(primeiro);
    }
    let mut maior = (tamanho(&primeiro)?, primeiro);
    for i in 1..unsafe { d.GetFrameCount()? } {
        let q = unsafe { d.GetFrame(i)? };
        let t = tamanho(&q)?;
        // Do mesmo tamanho, o último costuma ser o de mais cores.
        if t.0 >= maior.0.0 {
            maior = (t, q);
        }
    }
    Ok(maior.1)
}

fn orientacao(q: &IWICBitmapFrameDecode, tipo: Tipo) -> Option<Orientacao> {
    // O decodificador de HEIF e AVIF já entrega a foto em pé.
    if matches!(tipo, Tipo::Heif | Tipo::Avif) {
        return None;
    }
    let mut v = PROPVARIANT::default();
    unsafe {
        let m = q.GetMetadataQueryReader().ok()?;
        m.GetMetadataByName(w!("System.Photo.Orientation"), &mut v).ok()?;
    }
    u16::try_from(&v).ok().map(Orientacao::do_exif)
}

fn converter(
    f: &IWICImagingFactory,
    fonte: &IWICBitmapSource,
    cor: Option<&IWICColorContext>,
) -> Result<IWICBitmapSource> {
    unsafe {
        let mut fonte = fonte.clone();
        if let Some(cor) = cor {
            let srgb = f.CreateColorContext()?;
            srgb.InitializeFromExifColorSpace(1)?;
            let t = f.CreateColorTransformer()?;
            // Um perfil estragado não impede de ver a foto.
            if t.Initialize(&fonte, cor, &srgb, &GUID_WICPixelFormat32bppBGRA).is_ok() {
                fonte = t.cast()?;
            }
        }
        let c = f.CreateFormatConverter()?;
        c.Initialize(
            &fonte,
            &GUID_WICPixelFormat32bppPBGRA,
            WICBitmapDitherTypeNone,
            None,
            0.0,
            WICBitmapPaletteTypeCustom,
        )?;
        c.cast()
    }
}

/// O perfil de cor da foto, quando não é o sRGB, que dispensa a conversão.
fn contexto_de_cor(f: &IWICImagingFactory, q: &IWICBitmapFrameDecode) -> Result<Option<IWICColorContext>> {
    unsafe {
        let mut n = 0;
        if q.GetColorContexts(&mut [], &mut n).is_err() || n == 0 {
            return Ok(None);
        }
        let mut v = (0..n.min(8))
            .map(|_| f.CreateColorContext().map(Some))
            .collect::<Result<Vec<_>>>()?;
        if q.GetColorContexts(&mut v, &mut n).is_err() {
            return Ok(None);
        }
        for c in v.into_iter().flatten() {
            match c.GetType()? {
                t if t == WICColorContextProfile => {
                    let mut n = 0;
                    // Só para saber o tamanho; o erro de espaço curto é o esperado.
                    _ = c.GetProfileBytes(&mut [], &mut n);
                    let mut b = vec![0; n as usize];
                    if n > 0 && c.GetProfileBytes(&mut b, &mut n).is_ok() && !e_srgb(&b) {
                        return Ok(Some(c));
                    }
                }
                // 2 é o Adobe RGB; 1 é o sRGB, e o resto não diz nada.
                t if t == WICColorContextExifColorSpace && c.GetExifColorSpace()? == 2 => return Ok(Some(c)),
                _ => {}
            }
        }
        Ok(None)
    }
}

/// O nome do perfil vem em ASCII ou em UTF-16, conforme a versão.
fn e_srgb(perfil: &[u8]) -> bool {
    let tem = |t: &[u8]| perfil.windows(t.len()).any(|j| j == t);
    tem(b"sRGB") || tem(b"s\0R\0G\0B")
}

/// Bits de um arquivo pronto para gravar ou para entregar ao WinUI.
pub fn codificar(i: &Imagem, em: Saida) -> Result<Vec<u8>> {
    iniciar_com();
    unsafe {
        let f = fabrica()?;
        let s: IStream = SHCreateMemStream(None).ok_or_else(windows_core::Error::from_thread)?;
        gravar_em(&f, &s, i, em, None)?;
        let mut t = STATSTG::default();
        s.Stat(&mut t, STATFLAG_NONAME)?;
        s.Seek(0, STREAM_SEEK_SET, None)?;
        let mut v = vec![0; t.cbSize as usize];
        let mut lidos = 0;
        s.Read(v.as_mut_ptr().cast(), v.len() as u32, Some(&mut lidos)).ok()?;
        v.truncate(lidos as usize);
        Ok(v)
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Saida {
    /// Qualidade de 0 a 1.
    Jpeg(f32),
    Png,
    Tiff,
    Bmp,
}

impl Saida {
    fn recipiente(self) -> GUID {
        match self {
            Self::Jpeg(_) => GUID_ContainerFormatJpeg,
            Self::Png => GUID_ContainerFormatPng,
            Self::Tiff => GUID_ContainerFormatTiff,
            Self::Bmp => GUID_ContainerFormatBmp,
        }
    }
}

/// Grava em `destino`, que não pode existir. Os dados da câmera vêm de `original`, se for do mesmo formato.
pub fn gravar(destino: &Path, i: &Imagem, em: Saida, original: Option<&Path>) -> Result<()> {
    iniciar_com();
    unsafe {
        let f = fabrica()?;
        let dados = original.and_then(|o| {
            let d = f
                .CreateDecoderFromFilename(&HSTRING::from(o), None, GENERIC_READ, WICDecodeMetadataCacheOnLoad)
                .ok()?;
            (d.GetContainerFormat().ok()? == em.recipiente()).then(|| d.GetFrame(0).ok())?
        });
        let s = f.CreateStream()?;
        s.InitializeFromFilename(&HSTRING::from(destino), GENERIC_WRITE.0)?;
        gravar_em(&f, &s.cast()?, i, em, dados.as_ref())
    }
}

unsafe fn gravar_em(
    f: &IWICImagingFactory,
    s: &IStream,
    i: &Imagem,
    em: Saida,
    dados: Option<&IWICBitmapFrameDecode>,
) -> Result<()> {
    unsafe {
        let e = f.CreateEncoder(&em.recipiente(), null())?;
        e.Initialize(s, WICBitmapEncoderNoCache)?;
        let (mut q, mut opcoes) = (None, None);
        e.CreateNewFrame(&mut q, &mut opcoes)?;
        let q: IWICBitmapFrameEncode = q.unwrap();
        if let (Saida::Jpeg(qualidade), Some(o)) = (em, &opcoes) {
            qualidade_jpeg(o, qualidade)?;
        }
        q.Initialize(opcoes.as_ref())?;
        q.SetSize(i.largura, i.altura)?;
        if let Some(d) = dados {
            copiar_dados(d, &q);
        }
        let mut formato = match em {
            Saida::Jpeg(_) => GUID_WICPixelFormat24bppBGR,
            _ if i.opaca => GUID_WICPixelFormat24bppBGR,
            _ => GUID_WICPixelFormat32bppBGRA,
        };
        q.SetPixelFormat(&mut formato)?;
        // Escreve por faixas, sem uma segunda cópia da foto inteira.
        const FAIXA: usize = 64;
        let passo = i.largura as usize * 4;
        for faixa in i.pixels.chunks(passo * FAIXA) {
            let linhas = (faixa.len() / passo) as u32;
            let b = f.CreateBitmapFromMemory(i.largura, linhas, &GUID_WICPixelFormat32bppPBGRA, passo as u32, faixa)?;
            let c = f.CreateFormatConverter()?;
            c.Initialize(
                &b,
                &formato,
                WICBitmapDitherTypeNone,
                None,
                0.0,
                WICBitmapPaletteTypeCustom,
            )?;
            q.WriteSource(&c, null())?;
        }
        q.Commit()?;
        e.Commit()
    }
}

unsafe fn qualidade_jpeg(o: &IPropertyBag2, q: f32) -> Result<()> {
    let mut nome: Vec<u16> = "ImageQuality\0".encode_utf16().collect();
    let p = PROPBAG2 {
        pstrName: PWSTR(nome.as_mut_ptr()),
        ..Default::default()
    };
    unsafe { o.Write(1, &p, &VARIANT::from(q)) }
}

/// Data, câmera e lugar continuam na foto editada; o giro, não, porque já foi aplicado. Sem eles, a foto
/// ainda vale: por isso nada aqui é erro.
unsafe fn copiar_dados(d: &IWICBitmapFrameDecode, q: &IWICBitmapFrameEncode) {
    unsafe {
        if let (Ok(l), Ok(e)) = (d.cast::<IWICMetadataBlockReader>(), q.cast::<IWICMetadataBlockWriter>()) {
            _ = e.InitializeFromBlockReader(&l);
        }
        if let Ok(m) = q.GetMetadataQueryWriter() {
            _ = m.SetMetadataByName(w!("System.Photo.Orientation"), &PROPVARIANT::from(1u16));
            // A miniatura antiga mostraria a foto sem a edição.
            _ = m.RemoveMetadataByName(w!("/app1/thumb/"));
        }
    }
}

/// Muda só o giro gravado no arquivo, sem recomprimir a foto. Falha nos formatos que não o guardam ou quando
/// não há espaço reservado para ele.
pub fn gravar_giro(caminho: &Path, o: Orientacao) -> Result<()> {
    iniciar_com();
    unsafe {
        let f = fabrica()?;
        let d = f.CreateDecoderFromFilename(
            &HSTRING::from(caminho),
            None,
            GENERIC_READ | GENERIC_WRITE,
            WICDecodeMetadataCacheOnDemand,
        )?;
        let e = f.CreateFastMetadataEncoderFromFrameDecode(&d.GetFrame(0)?)?;
        e.GetMetadataQueryWriter()?
            .SetMetadataByName(w!("System.Photo.Orientation"), &PROPVARIANT::from(o.para_exif()))?;
        e.Commit()
    }
}
