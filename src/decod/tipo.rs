//! Reconhece o tipo de uma foto pelo conteúdo; o nome só decide quando o conteúdo não basta.

use std::fs::File;
use std::io::{self, Read};
use std::path::Path;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tipo {
    Jpeg,
    Png,
    Gif,
    Bmp,
    Tiff,
    Icone,
    Webp,
    Heif,
    Avif,
    JpegXr,
    Dds,
    Raw,
    JpegXl,
    Jpeg2000,
    Svg,
    Psd,
    Exr,
    Hdr,
    Qoi,
    Tga,
    Pnm,
    Farbfeld,
    /// Formatos antigos ou raros, entregues ao `image-extras`.
    Pcx,
    Sgi,
    Xbm,
    Xpm,
    Wbmp,
    Icns,
    Ora,
    Outro,
}

use Tipo::*;

/// Extensões procuradas nas pastas e oferecidas ao Windows.
pub const EXTENSOES: &[(&str, Tipo)] = &[
    ("jpg", Jpeg),
    ("jpeg", Jpeg),
    ("jpe", Jpeg),
    ("jfif", Jpeg),
    ("png", Png),
    ("apng", Png),
    ("gif", Gif),
    ("bmp", Bmp),
    ("dib", Bmp),
    ("tif", Tiff),
    ("tiff", Tiff),
    ("ico", Icone),
    ("cur", Icone),
    ("webp", Webp),
    ("heic", Heif),
    ("heif", Heif),
    ("hif", Heif),
    ("avif", Avif),
    ("jxr", JpegXr),
    ("wdp", JpegXr),
    ("hdp", JpegXr),
    ("dds", Dds),
    ("jxl", JpegXl),
    ("jp2", Jpeg2000),
    ("j2k", Jpeg2000),
    ("jpf", Jpeg2000),
    ("jpx", Jpeg2000),
    ("j2c", Jpeg2000),
    ("svg", Svg),
    ("svgz", Svg),
    ("psd", Psd),
    ("psb", Psd),
    ("exr", Exr),
    ("hdr", Hdr),
    ("qoi", Qoi),
    ("tga", Tga),
    ("pbm", Pnm),
    ("pgm", Pnm),
    ("ppm", Pnm),
    ("pnm", Pnm),
    ("pam", Pnm),
    ("ff", Farbfeld),
    ("pcx", Pcx),
    ("sgi", Sgi),
    ("rgb", Sgi),
    ("bw", Sgi),
    ("xbm", Xbm),
    ("xpm", Xpm),
    ("wbmp", Wbmp),
    ("icns", Icns),
    ("ora", Ora),
    ("dng", Raw),
    ("cr2", Raw),
    ("cr3", Raw),
    ("crw", Raw),
    ("nef", Raw),
    ("nrw", Raw),
    ("arw", Raw),
    ("srf", Raw),
    ("sr2", Raw),
    ("raf", Raw),
    ("orf", Raw),
    ("ori", Raw),
    ("rw2", Raw),
    ("rwl", Raw),
    ("pef", Raw),
    ("srw", Raw),
    ("3fr", Raw),
    ("fff", Raw),
    ("iiq", Raw),
    ("mrw", Raw),
    ("x3f", Raw),
    ("erf", Raw),
    ("kdc", Raw),
    ("dcr", Raw),
    ("mos", Raw),
    ("mef", Raw),
    ("gpr", Raw),
];

/// Começo do nome dos rascunhos, que não são fotos do usuário.
pub const RASCUNHO: &str = ".sharkfotos-";

/// Pela extensão do arquivo.
pub fn pelo_nome(caminho: &Path) -> Option<Tipo> {
    let e = caminho.extension()?.to_str()?;
    EXTENSOES
        .iter()
        .find(|(n, _)| n.eq_ignore_ascii_case(e))
        .map(|&(_, t)| t)
}

pub fn e_foto(caminho: &Path) -> bool {
    let rascunho = |n: &std::ffi::OsStr| n.as_encoded_bytes().starts_with(RASCUNHO.as_bytes());
    pelo_nome(caminho).is_some() && !caminho.file_name().is_some_and(rascunho)
}

impl Tipo {
    pub fn descobrir(caminho: &Path) -> io::Result<Self> {
        let mut inicio = Vec::with_capacity(512);
        File::open(caminho)?.take(512).read_to_end(&mut inicio)?;
        let nome = pelo_nome(caminho);
        // Quase todo RAW é um TIFF por fora.
        if nome == Some(Raw) && !matches!(pelo_conteudo(&inicio), Some(Jpeg | Png)) {
            return Ok(Raw);
        }
        Ok(pelo_conteudo(&inicio).or(nome).unwrap_or(Outro))
    }

    /// Se o WIC é tentado antes dos decodificadores em Rust.
    pub(super) fn do_wic(self) -> bool {
        matches!(
            self,
            Jpeg | Png | Gif | Bmp | Tiff | Icone | Webp | Heif | Avif | JpegXr | Dds | Outro
        )
    }

    /// Formatos que podem ter vários quadros.
    pub fn pode_mover(self) -> bool {
        matches!(self, Gif | Webp | Png)
    }

    pub fn nome(self) -> &'static str {
        match self {
            Jpeg => "JPEG",
            Png => "PNG",
            Gif => "GIF",
            Bmp => "BMP",
            Tiff => "TIFF",
            Icone => "Ícone",
            Webp => "WebP",
            Heif => "HEIF",
            Avif => "AVIF",
            JpegXr => "JPEG XR",
            Dds => "DDS",
            Raw => "RAW",
            JpegXl => "JPEG XL",
            Jpeg2000 => "JPEG 2000",
            Svg => "SVG",
            Psd => "Photoshop",
            Exr => "OpenEXR",
            Hdr => "Radiance HDR",
            Qoi => "QOI",
            Tga => "TGA",
            Pnm => "Netpbm",
            Farbfeld => "Farbfeld",
            Pcx => "PCX",
            Sgi => "SGI",
            Xbm => "XBM",
            Xpm => "XPM",
            Wbmp => "WBMP",
            Icns => "Ícone da Apple",
            Ora => "OpenRaster",
            Outro => "Imagem",
        }
    }
}

fn pelo_conteudo(b: &[u8]) -> Option<Tipo> {
    let em = |onde: usize, s: &[u8]| b.get(onde..).is_some_and(|b| b.starts_with(s));
    let t = match b {
        _ if em(0, b"\xff\xd8\xff") => Jpeg,
        _ if em(0, b"\x89PNG\r\n\x1a\n") => Png,
        _ if em(0, b"GIF8") => Gif,
        _ if em(0, b"BM") => Bmp,
        _ if em(0, b"II\xbc") => JpegXr,
        _ if em(0, b"II*\0") || em(0, b"MM\0*") || em(0, b"II+\0") || em(0, b"MM\0+") => Tiff,
        _ if em(0, b"RIFF") && em(8, b"WEBP") => Webp,
        _ if em(4, b"ftyp") => marca(b)?,
        _ if em(0, b"DDS ") => Dds,
        _ if em(0, b"\xff\x0a") || em(4, b"JXL \r\n\x87\n") => JpegXl,
        _ if em(4, b"jP  \r\n\x87\n") || em(0, b"\xff\x4f\xff\x51") => Jpeg2000,
        _ if em(0, b"8BPS") => Psd,
        _ if em(0, b"\x76\x2f\x31\x01") => Exr,
        _ if em(0, b"#?RADIANCE") || em(0, b"#?RGBE") => Hdr,
        _ if em(0, b"qoif") => Qoi,
        _ if em(0, b"farbfeld") => Farbfeld,
        _ if em(0, b"icns") => Icns,
        _ if em(0, b"\x01\xda") => Sgi,
        _ if em(0, b"/* XPM */") => Xpm,
        _ if e_svg(b) => Svg,
        _ => return None,
    };
    Some(t)
}

/// Os formatos em caixas dizem o que são por marcas de quatro letras: a principal e as compatíveis.
fn marca(b: &[u8]) -> Option<Tipo> {
    let fim = u32::from_be_bytes(b.get(..4)?.try_into().ok()?) as usize;
    let marcas = b.get(8..fim.min(b.len()))?;
    let tem = |m: &[u8]| marcas.as_chunks::<4>().0.iter().any(|c| c == m);
    if tem(b"crx ") {
        Some(Raw)
    } else if tem(b"avif") || tem(b"avis") {
        Some(Avif)
    } else if [b"heic", b"heix", b"hevc", b"heim", b"heis", b"mif1", b"msf1"]
        .iter()
        .any(|m| tem(*m))
    {
        Some(Heif)
    } else {
        None
    }
}

fn e_svg(b: &[u8]) -> bool {
    let t = String::from_utf8_lossy(b);
    let t = t.trim_start_matches('\u{feff}').trim_start();
    t.starts_with("<svg") || (t.starts_with('<') && t.contains("<svg"))
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn conteudo_reconhecido() {
        assert_eq!(pelo_conteudo(b"\xff\xd8\xff\xe0"), Some(Jpeg));
        assert_eq!(pelo_conteudo(b"\0\0\0\x18ftypmif1\0\0\0\0mif1heic"), Some(Heif));
        assert_eq!(pelo_conteudo(b"\0\0\0\x1cftypmif1\0\0\0\0mif1avifmiaf"), Some(Avif));
        assert_eq!(pelo_conteudo(b"\0\0\0\x18ftypcrx \0\0\0\x01crx isom"), Some(Raw));
        assert_eq!(pelo_conteudo(b"\0\0\0\x18ftypmp42\0\0\0\0isommp42"), None);
        assert_eq!(pelo_conteudo(b"<?xml version=\"1.0\"?><svg xmlns=\"\">"), Some(Svg));
        assert_eq!(pelo_conteudo(b"<html>"), None);
        assert_eq!(pelo_conteudo(b""), None);
    }

    #[test]
    fn extensoes_sem_repetir() {
        let mut v: Vec<_> = EXTENSOES.iter().map(|e| e.0).collect();
        v.sort_unstable();
        let n = v.len();
        v.dedup();
        assert_eq!(v.len(), n);
        assert!(e_foto(Path::new("C:\\a\\IMG.JPG")));
        assert!(!e_foto(Path::new("video.mp4")) && !e_foto(Path::new("jpg")));
        // Na versão da loja, é o manifesto que oferece o app no *Abrir com*.
        let manifesto = include_str!("../../loja/AppxManifest.xml");
        assert_eq!(manifesto.matches("<uap:FileType>").count(), n);
        assert!(
            v.iter()
                .all(|e| manifesto.contains(&format!("<uap:FileType>.{e}</uap:FileType>")))
        );
    }
}
