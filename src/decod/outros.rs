//! Os decodificadores em Rust, para o que o Windows não abre.

use super::{Aberta, Falha, Imagem, Orientacao, Pedido, Resultado, Tipo, conferir, cor::do_linear, formato, psd};
use image::{DynamicImage, ImageDecoder, ImageFormat, ImageReader};
use std::fs;
use std::io::Cursor;
use std::path::Path;
use std::sync::{LazyLock, Once};

pub(super) fn ler(caminho: &Path, p: Pedido, tipo: Tipo) -> Resultado<Aberta> {
    let b = fs::read(caminho).map_err(|e| Falha::Leitura(e.to_string()))?;
    if tipo == Tipo::Svg {
        return svg(&b, p);
    }
    let (inteira, orientacao) = match tipo {
        Tipo::JpegXl => (jxl(&b)?, None),
        Tipo::Heif => (heif(&b)?, None),
        Tipo::Avif => (avif(&b)?, Some(giro_da_caixa(&b))),
        Tipo::Jpeg2000 => (jpeg2000(&b)?, None),
        Tipo::Psd => (psd::ler(&b)?, None),
        _ => comum(&b, caminho, tipo)?,
    };
    drop(b);
    let natural = (inteira.largura, inteira.altura);
    let orientacao = orientacao.unwrap_or_default();
    let (t, r) = p.medir(natural, orientacao);
    let mut imagem = if t == natural {
        inteira
    } else {
        inteira.reduzir(t.0, t.1)
    };
    if (r.largura, r.altura) != t {
        imagem = imagem.recortar(r);
    }
    Ok(Aberta {
        imagem,
        natural,
        orientacao,
        tipo,
        vetorial: false,
    })
}

/// O que uma imagem pode ocupar depois de aberta por aqui: 500 milhões de pontos em RGBA.
const MAIOR: u64 = 2 << 30;

/// O crate `image`, mais os formatos raros do `image-extras`.
fn comum(b: &[u8], caminho: &Path, tipo: Tipo) -> Resultado<(Imagem, Option<Orientacao>)> {
    static RAROS: Once = Once::new();
    RAROS.call_once(image_extras::register);
    let mut r = ImageReader::new(Cursor::new(b));
    let conhecido = match tipo {
        Tipo::Jpeg => Some(ImageFormat::Jpeg),
        Tipo::Png => Some(ImageFormat::Png),
        Tipo::Gif => Some(ImageFormat::Gif),
        Tipo::Bmp => Some(ImageFormat::Bmp),
        Tipo::Tiff => Some(ImageFormat::Tiff),
        Tipo::Icone => Some(ImageFormat::Ico),
        Tipo::Webp => Some(ImageFormat::WebP),
        Tipo::Exr => Some(ImageFormat::OpenExr),
        Tipo::Hdr => Some(ImageFormat::Hdr),
        Tipo::Qoi => Some(ImageFormat::Qoi),
        Tipo::Tga => Some(ImageFormat::Tga),
        Tipo::Pnm => Some(ImageFormat::Pnm),
        Tipo::Farbfeld => Some(ImageFormat::Farbfeld),
        _ => None,
    };
    if let Some(f) = conhecido {
        r.set_format(f);
    } else {
        // Os raros se registram pela extensão.
        r = ImageReader::open(caminho)
            .map_err(|e| Falha::Leitura(e.to_string()))
            .and_then(|a| {
                let f = a.format();
                let mut r = ImageReader::new(Cursor::new(b));
                match f {
                    Some(f) => {
                        r.set_format(f);
                        Ok(r)
                    }
                    None => r.with_guessed_format().map_err(formato),
                }
            })?;
    }
    let mut d = r.into_decoder().map_err(formato)?;
    let (l, a) = d.dimensions();
    conferir(l, a)?;
    // Estes leem a imagem inteira, e um arquivo de poucos KB pode dizer que ela ocupa 16 GB.
    if d.total_bytes() > MAIOR {
        return Err(formato(format!("imagem grande demais ({l}x{a})")));
    }
    let o = d
        .orientation()
        .ok()
        .map(|o| Orientacao::do_exif(u16::from(o.to_exif())));
    let i = DynamicImage::from_decoder(d).map_err(formato)?;
    Ok((de_dinamica(i), o))
}

fn de_dinamica(i: DynamicImage) -> Imagem {
    let (l, a) = (i.width(), i.height());
    let rgba = match i {
        // Estes vêm em luz linear.
        DynamicImage::ImageRgb32F(_) | DynamicImage::ImageRgba32F(_) => i
            .into_rgba32f()
            .as_chunks::<4>()
            .0
            .iter()
            .flat_map(|p| {
                [
                    do_linear(p[0]),
                    do_linear(p[1]),
                    do_linear(p[2]),
                    (p[3].clamp(0.0, 1.0) * 255.0) as u8,
                ]
            })
            .collect(),
        i => i.into_rgba8().into_raw(),
    };
    Imagem::de_rgba(l, a, rgba)
}

fn jxl(b: &[u8]) -> Resultado<Imagem> {
    use jxl_oxide::{EnumColourEncoding, JxlImage, RenderingIntent};
    let mut i = JxlImage::read_with_defaults(Cursor::new(b)).map_err(formato)?;
    conferir(i.width(), i.height())?;
    i.request_color_encoding(EnumColourEncoding::srgb(RenderingIntent::Relative));
    let r = i.render_frame(0).map_err(formato)?;
    // Já vem em pé, com cor e transparência juntas.
    let mut s = r.stream();
    let (l, a, n) = (s.width(), s.height(), s.channels() as usize);
    let mut v = vec![0u8; l as usize * a as usize * n];
    s.write_to_buffer(&mut v);
    rgba_de(l, a, n, v)
}

/// De 1 (cinza), 2 (cinza e transparência), 3 ou 4 canais.
fn rgba_de(l: u32, a: u32, canais: usize, v: Vec<u8>) -> Resultado<Imagem> {
    let rgba = match canais {
        1 => v.iter().flat_map(|&c| [c, c, c, 255]).collect(),
        2 => v
            .as_chunks::<2>()
            .0
            .iter()
            .flat_map(|p| [p[0], p[0], p[0], p[1]])
            .collect(),
        3 => v
            .as_chunks::<3>()
            .0
            .iter()
            .flat_map(|p| [p[0], p[1], p[2], 255])
            .collect(),
        4 => v,
        n => return Err(Falha::Formato(format!("{n} canais de cor"))),
    };
    Ok(Imagem::de_rgba(l, a, rgba))
}

/// Só quando falta a extensão de HEVC no Windows.
fn heif(b: &[u8]) -> Resultado<Imagem> {
    let i = heic_decoder::probe(b).map_err(formato)?;
    conferir(i.width as u32, i.height as u32)?;
    let i = heic_decoder::decode(b).map_err(formato)?;
    let c = i.to_rgba16().map_err(formato)?;
    let v = c.data.iter().map(|&v| (v >> 8) as u8).collect();
    Ok(Imagem::de_rgba(c.width as u32, c.height as u32, v))
}

/// Só quando falta a extensão de AV1 no Windows.
fn avif(b: &[u8]) -> Resultado<Imagem> {
    use avif_decode::{Decoder, Image};
    let i = Decoder::from_avif(b).and_then(Decoder::to_image).map_err(formato)?;
    let alto = |v: u16| (v >> 8) as u8;
    let (l, a, v): (usize, usize, Vec<u8>) = match i {
        Image::Rgb8(i) => (
            i.width(),
            i.height(),
            i.pixels().flat_map(|p| [p.r, p.g, p.b, 255]).collect(),
        ),
        Image::Rgba8(i) => (
            i.width(),
            i.height(),
            i.pixels().flat_map(|p| [p.r, p.g, p.b, p.a]).collect(),
        ),
        Image::Rgb16(i) => (
            i.width(),
            i.height(),
            i.pixels()
                .flat_map(|p| [alto(p.r), alto(p.g), alto(p.b), 255])
                .collect(),
        ),
        Image::Rgba16(i) => (
            i.width(),
            i.height(),
            i.pixels()
                .flat_map(|p| [alto(p.r), alto(p.g), alto(p.b), alto(p.a)])
                .collect(),
        ),
        Image::Gray8(i) => (
            i.width(),
            i.height(),
            i.pixels()
                .flat_map(|p| [p.value(); 3].into_iter().chain([255]))
                .collect(),
        ),
        Image::Gray16(i) => (
            i.width(),
            i.height(),
            i.pixels()
                .flat_map(|p| [alto(p.value()); 3].into_iter().chain([255]))
                .collect(),
        ),
    };
    Ok(Imagem::de_rgba(l as u32, a as u32, v))
}

/// O giro de um AVIF fica nas caixas `irot`, no sentido contrário ao do relógio, e `imir`.
fn giro_da_caixa(b: &[u8]) -> Orientacao {
    let inicio = &b[..b.len().min(64 * 1024)];
    let valor = |nome: &[u8]| {
        let i = inicio.windows(4).position(|j| j == nome)?;
        inicio.get(i + 4).copied()
    };
    let o = Orientacao::default().girar(valor(b"irot").map_or(0, |g| (4 - g % 4) % 4));
    match valor(b"imir").map(|e| e & 1) {
        // De cima para baixo é o mesmo que de lado mais meia volta.
        Some(0) => o.espelhar().girar(2),
        Some(_) => o.espelhar(),
        None => o,
    }
}

fn jpeg2000(b: &[u8]) -> Resultado<Imagem> {
    use hayro_jpeg2000::{DecodeSettings, Image};
    let i = Image::new(b, &DecodeSettings::default()).map_err(|e| Falha::Formato(format!("{e:?}")))?;
    conferir(i.width(), i.height())?;
    drop(i);
    let d = hayro_jpeg2000::integration::Jp2Decoder::new(Cursor::new(b)).map_err(formato)?;
    DynamicImage::from_decoder(d).map(de_dinamica).map_err(formato)
}

fn svg(b: &[u8], p: Pedido) -> Resultado<Aberta> {
    use resvg::{tiny_skia, usvg};
    /// As fontes do Windows só são lidas quando um SVG com texto precisa delas.
    static FONTES: LazyLock<usvg::FontdbResolver> = LazyLock::new(usvg::FontdbResolver::system);
    let mut recursos = usvg::Resolvers {
        font: &*FONTES,
        ..Default::default()
    };
    // Um SVG não busca outros arquivos do computador nem da rede: só vale o que veio dentro dele.
    recursos.image_href.resolve_string = Box::new(|_, _, _| None);
    let desenho = usvg::Tree::from_data(b, &usvg::Options::default(), &recursos).map_err(formato)?;
    let t = desenho.size();
    let natural = ((t.width().ceil() as u32).max(1), (t.height().ceil() as u32).max(1));
    // Um desenho pequeno, como um ícone, é feito já no tamanho da tela.
    let (inteira, r) = match p {
        Pedido::Caber(Some((l, a))) => {
            let e = (f64::from(l) / f64::from(natural.0)).min(f64::from(a) / f64::from(natural.1));
            let lado = |n: u32| ((f64::from(n) * e).round() as u32).max(1);
            let t = (lado(natural.0), lado(natural.1));
            (t, super::Regiao::inteira(t))
        }
        p => p.medir(natural, Orientacao::default()),
    };
    conferir(r.largura, r.altura)?;
    let mut tela = tiny_skia::Pixmap::new(r.largura, r.altura).ok_or_else(|| formato("tamanho inválido"))?;
    let e = (inteira.0 as f32 / t.width(), inteira.1 as f32 / t.height());
    let m = tiny_skia::Transform::from_scale(e.0, e.1).post_translate(-(r.x as f32), -(r.y as f32));
    resvg::render(&desenho, m, &mut tela.as_mut());
    let mut pixels = tela.take();
    for p in pixels.as_chunks_mut::<4>().0 {
        p.swap(0, 2);
    }
    Ok(Aberta {
        imagem: Imagem::nova(r.largura, r.altura, pixels),
        natural,
        orientacao: Orientacao::default(),
        tipo: Tipo::Svg,
        vetorial: true,
    })
}
