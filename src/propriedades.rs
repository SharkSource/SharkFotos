//! Data, câmera e tamanho da foto, lidos pelo sistema de propriedades do Windows, o mesmo do Explorador.

use crate::decod::{
    Orientacao, RASCUNHO, Tipo,
    wic::{self, iniciar_com},
};
use crate::{giro, tempo};
use std::path::{Path, PathBuf};
use std::{fs, process};
use windows::Win32::Foundation::{FILETIME, PROPERTYKEY};
use windows::Win32::Storage::EnhancedStorage::*;
use windows::Win32::System::Com::CoTaskMemFree;
use windows::Win32::System::Com::StructuredStorage::{InitPropVariantFromFileTime, PROPVARIANT, PropVariantToFileTime};
use windows::Win32::System::Variant::PSTF_UTC;
use windows::Win32::UI::Shell::PropertiesSystem::{
    GETPROPERTYSTOREFLAGS, GPS_DEFAULT, GPS_READWRITE, IPropertyStore, PDFF_DEFAULT, PSFormatForDisplayAlloc,
    SHGetPropertyStoreFromParsingName,
};
use windows_core::HSTRING;

struct Loja(IPropertyStore);

impl Loja {
    fn abrir(caminho: &Path) -> Option<Self> {
        Self::com(caminho, GPS_DEFAULT).ok()
    }

    fn com(caminho: &Path, modo: GETPROPERTYSTOREFLAGS) -> windows_core::Result<Self> {
        iniciar_com();
        // SAFETY: o texto vive durante a chamada.
        unsafe { SHGetPropertyStoreFromParsingName(&HSTRING::from(caminho), None, modo).map(Self) }
    }

    fn valor(&self, chave: &PROPERTYKEY) -> Option<PROPVARIANT> {
        // SAFETY: a chave vive durante a chamada.
        unsafe { self.0.GetValue(chave).ok() }.filter(|v| !v.is_empty())
    }

    fn numero(&self, chave: &PROPERTYKEY) -> Option<u32> {
        u32::try_from(&self.valor(chave)?).ok()
    }

    /// Como o Explorador mostra, no idioma do Windows.
    fn texto(&self, chave: &PROPERTYKEY) -> Option<String> {
        let v = self.valor(chave)?;
        // SAFETY: o Windows aloca o texto, copiado antes de ser liberado.
        unsafe {
            let t = PSFormatForDisplayAlloc(chave, &v, PDFF_DEFAULT).ok()?;
            let s = t.to_string().ok();
            CoTaskMemFree(Some(t.0.cast()));
            s.map(|s| s.trim().to_string()).filter(|s| !s.is_empty())
        }
    }

    fn tirada(&self) -> Option<i64> {
        let v = self.valor(&PKEY_Photo_DateTaken)?;
        // SAFETY: o valor vive durante a chamada.
        let f: FILETIME = unsafe { PropVariantToFileTime(&v, PSTF_UTC).ok()? };
        Some(tempo::do_filetime(f))
    }

    fn tamanho(&self) -> Option<(u32, u32)> {
        let t = (
            self.numero(&PKEY_Image_HorizontalSize)?,
            self.numero(&PKEY_Image_VerticalSize)?,
        );
        let o = self.valor(&PKEY_Photo_Orientation).and_then(|v| u16::try_from(&v).ok());
        Some(o.map(Orientacao::do_exif).unwrap_or_default().tamanho(t))
    }
}

/// Só o que a galeria usa: quando foi tirada e o tamanho em pé.
pub fn resumo(caminho: &Path) -> (Option<i64>, Option<(u32, u32)>) {
    Loja::abrir(caminho).map_or((None, None), |l| (l.tirada(), l.tamanho()))
}

/// Tudo o que o painel de informações mostra. Cada par é o nome e o valor.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Detalhes {
    pub tirada: Option<i64>,
    pub camera: Vec<(&'static str, String)>,
    /// Pontos por polegada e bits por ponto.
    pub dpi: Option<u32>,
    pub bits: Option<u32>,
}

/// Páginas ou quadros, e se o PNG é animado.
fn quadros(caminho: &Path) -> (Option<u32>, bool) {
    let animado = fs::read(caminho)
        .is_ok_and(|b| b.starts_with(b"\x89PNG") && b.windows(4).take_while(|t| *t != b"IDAT").any(|t| t == b"acTL"));
    (wic::quadros(caminho), animado)
}

/// Os tipos em que o Windows sabe gravar a data. Perguntar a ele exigiria abrir a foto para escrita, o que espera para
/// sempre se alguém a estiver lendo.
pub fn guarda_data(tipo: Tipo) -> bool {
    matches!(tipo, Tipo::Jpeg | Tipo::Png | Tipo::Tiff | Tipo::Heif | Tipo::Avif)
}

/// Grava quando a foto foi tirada, sem recomprimir. O Windows mexe em uma cópia, trocada no fim.
pub fn gravar_data(caminho: &Path, momento: i64) -> Result<(), String> {
    let extensao = caminho.extension().unwrap_or_default().to_string_lossy();
    // É pela extensão que o Windows sabe como gravar.
    let rascunho: PathBuf = caminho.with_file_name(format!("{RASCUNHO}{}.{extensao}", process::id()));
    let r = (|| {
        fs::copy(caminho, &rascunho).map_err(|e| e.to_string())?;
        // SAFETY: o valor e a chave vivem durante as chamadas.
        (|| unsafe {
            let l = Loja::com(&rascunho, GPS_READWRITE)?;
            let v = InitPropVariantFromFileTime(&tempo::para_filetime(momento))?;
            l.0.SetValue(&PKEY_Photo_DateTaken, &v)?;
            l.0.Commit()
        })()
        .map_err(|e| e.message())?;
        // O Windows só conhece o primeiro quadro de um PNG animado, e pode deixar páginas para trás.
        if quadros(&rascunho) != quadros(caminho) {
            return Err("partes da foto se perderiam".into());
        }
        giro::trocar(&rascunho, caminho).map_err(|e| e.to_string())
    })();
    if r.is_err() {
        _ = fs::remove_file(&rascunho);
    }
    r
}

pub fn detalhes(caminho: &Path) -> Detalhes {
    let Some(l) = Loja::abrir(caminho) else {
        return Detalhes::default();
    };
    let campos = [
        ("Fabricante", &PKEY_Photo_CameraManufacturer),
        ("Câmera", &PKEY_Photo_CameraModel),
        ("Lente", &PKEY_Photo_LensModel),
        ("Abertura", &PKEY_Photo_FNumber),
        ("Exposição", &PKEY_Photo_ExposureTime),
        ("ISO", &PKEY_Photo_ISOSpeed),
        ("Distância focal", &PKEY_Photo_FocalLength),
        ("Flash", &PKEY_Photo_Flash),
        ("Autor", &PKEY_Author),
        ("Programa", &PKEY_ApplicationName),
    ];
    let camera = campos.iter().filter_map(|(n, c)| Some((*n, l.texto(c)?))).collect();
    let dpi = l
        .valor(&PKEY_Image_HorizontalResolution)
        .and_then(|v| f64::try_from(&v).ok());
    Detalhes {
        tirada: l.tirada(),
        camera,
        dpi: dpi.map(|v| v.round() as u32).filter(|v| *v > 0),
        bits: l.numero(&PKEY_Image_BitDepth),
    }
}

#[cfg(test)]
mod testes {
    use super::*;
    use crate::decod;

    #[test]
    fn muda_so_a_data() {
        let p = std::env::temp_dir().join(format!("sharkfotos-data-{}.jpg", process::id()));
        let pixels = (0..64 * 48).flat_map(|i| [i as u8, (i / 64) as u8, 90, 255]).collect();
        let i = decod::Imagem {
            largura: 64,
            altura: 48,
            pixels,
            opaca: true,
        };
        fs::write(&p, wic::codificar(&i, wic::Saida::Jpeg(0.9)).unwrap()).unwrap();
        let antes = decod::abrir(&p, None).unwrap().imagem;
        for momento in [1_000_000_020, 1_798_372_860] {
            gravar_data(&p, momento).unwrap();
            assert_eq!(resumo(&p).0, Some(momento));
        }
        assert!(decod::abrir(&p, None).unwrap().imagem.pixels == antes.pixels);
        fs::remove_file(&p).unwrap();
    }
}
