//! Data, câmera e tamanho da foto, lidos pelo sistema de propriedades do Windows, o mesmo do Explorador.

use crate::decod::{Orientacao, wic::iniciar_com};
use crate::tempo;
use std::path::Path;
use windows::Win32::Foundation::{FILETIME, PROPERTYKEY};
use windows::Win32::Storage::EnhancedStorage::*;
use windows::Win32::System::Com::CoTaskMemFree;
use windows::Win32::System::Com::StructuredStorage::{PROPVARIANT, PropVariantToFileTime};
use windows::Win32::System::Variant::PSTF_UTC;
use windows::Win32::UI::Shell::PropertiesSystem::{
    GPS_DEFAULT, IPropertyStore, PDFF_DEFAULT, PSFormatForDisplayAlloc, SHGetPropertyStoreFromParsingName,
};
use windows_core::HSTRING;

struct Loja(IPropertyStore);

impl Loja {
    fn abrir(caminho: &Path) -> Option<Self> {
        iniciar_com();
        // SAFETY: o texto vive durante a chamada.
        unsafe {
            SHGetPropertyStoreFromParsingName(&HSTRING::from(caminho), None, GPS_DEFAULT)
                .ok()
                .map(Self)
        }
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
