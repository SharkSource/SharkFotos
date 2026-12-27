//! GIF, WebP e PNG animados: decodifica um quadro por vez e o entrega na hora certa.

use crate::decod::{Imagem, Tipo};
use image::codecs::{gif::GifDecoder, png::PngDecoder, webp::WebPDecoder};
use image::{AnimationDecoder, Frames, ImageResult};
use std::io::Cursor;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::time::{Duration, Instant};

/// Quadros mais curtos que isto são tratados como os navegadores fazem: 100 ms.
const MINIMO: Duration = Duration::from_millis(20);
const PADRAO: Duration = Duration::from_millis(100);

/// Para a animação ao ser descartada.
pub struct Animacao(Arc<AtomicBool>);

impl Drop for Animacao {
    fn drop(&mut self) {
        self.0.store(true, Relaxed);
    }
}

fn quadros(tipo: Tipo, b: &[u8]) -> ImageResult<Option<Frames<'_>>> {
    let b = Cursor::new(b);
    Ok(match tipo {
        Tipo::Gif => Some(GifDecoder::new(b)?.into_frames()),
        Tipo::Webp => {
            let d = WebPDecoder::new(b)?;
            d.has_animation().then(|| d.into_frames())
        }
        Tipo::Png => {
            let d = PngDecoder::new(b)?;
            if d.is_apng()? {
                Some(d.apng()?.into_frames())
            } else {
                None
            }
        }
        _ => None,
    })
}

/// Só faz algo se o arquivo tiver mais de um quadro. `mostrar` recebe cada um na hora dele; `pausada` diz
/// se ninguém está vendo.
pub fn tocar(
    caminho: PathBuf,
    tipo: Tipo,
    pausada: impl Fn() -> bool + Send + 'static,
    mostrar: impl Fn(Arc<Imagem>) + Send + 'static,
) -> Option<Animacao> {
    if !tipo.pode_mover() {
        return None;
    }
    let parar = Arc::new(AtomicBool::new(false));
    let dela = Arc::clone(&parar);
    std::thread::Builder::new()
        .name("animação".into())
        .spawn(move || {
            let Ok(b) = std::fs::read(&caminho) else { return };
            // Repete para sempre, decodificando de novo: guardar todos os quadros custaria muita memória.
            while rodada(tipo, &b, &dela, &pausada, &mostrar).is_some() {}
        })
        .ok()?;
    Some(Animacao(parar))
}

/// Uma volta inteira. `None` quando é hora de parar ou não há o que animar.
fn rodada(
    tipo: Tipo,
    b: &[u8],
    parar: &AtomicBool,
    pausada: &dyn Fn() -> bool,
    mostrar: &dyn Fn(Arc<Imagem>),
) -> Option<()> {
    let mut n = 0;
    let mut quando = Instant::now();
    for q in quadros(tipo, b).ok()?? {
        // Um defeito no meio não apaga os quadros que já passaram.
        let Ok(q) = q else { break };
        let espera = Duration::from(q.delay());
        let i = q.into_buffer();
        let (l, a) = i.dimensions();
        let i = Arc::new(Imagem::de_rgba(l, a, i.into_raw()));
        std::thread::sleep(quando.saturating_duration_since(Instant::now()));
        while pausada() && !parar.load(Relaxed) {
            std::thread::sleep(Duration::from_millis(250));
            quando = Instant::now();
        }
        if parar.load(Relaxed) {
            return None;
        }
        mostrar(i);
        n += 1;
        // Atrasada, segue do ponto em que está em vez de correr atrás.
        quando = quando.max(Instant::now()) + if espera < MINIMO { PADRAO } else { espera };
    }
    std::thread::sleep(quando.saturating_duration_since(Instant::now()));
    (n > 1).then_some(())
}
