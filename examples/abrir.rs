//! Abre fotos e mostra tempo e tamanho; com `--folha arquivo.png`, monta tudo em uma imagem para conferir a olho:
//! em cada par, a da esquerda é como o app abre e a da direita, só com os decodificadores em Rust.
//!
//! `cargo run --example abrir -- foto.heic outra.jxl --folha target/folha.png`

use image::{Rgba, RgbaImage, imageops};
use nucleo::decod::{self, wic};
use std::path::{Path, PathBuf};
use std::time::Instant;

type Abrir = fn(&Path, Option<(u32, u32)>) -> decod::Resultado<decod::Aberta>;

fn main() {
    let mut fotos = Vec::new();
    let mut saida = None;
    let mut args = std::env::args().skip(1);
    while let Some(a) = args.next() {
        if a == "--folha" {
            saida = args.next().map(PathBuf::from);
        } else {
            fotos.push(PathBuf::from(a));
        }
    }
    let (lado, colunas) = (240, 8);
    let linhas = (fotos.len() as u32 * 2).div_ceil(colunas);
    let mut folha = RgbaImage::from_pixel(lado * colunas, lado * linhas, Rgba([128, 128, 128, 255]));
    let mut casa = 0;
    for f in fotos {
        let nome = f.file_name().unwrap().to_string_lossy().into_owned();
        for (como, abrir) in [("app", decod::abrir as Abrir), ("rust", decod::abrir_so_em_rust)] {
            let quando = Instant::now();
            let r = abrir(&f, Some((1200, 900)));
            let ms = quando.elapsed().as_millis();
            match r {
                Ok(a) => {
                    println!(
                        "{nome:<16} {como:<5} {ms:>5} ms  {:<10} {:?} -> {}x{} {:?}{}",
                        a.tipo.nome(),
                        a.natural,
                        a.imagem.largura,
                        a.imagem.altura,
                        a.orientacao,
                        if a.imagem.opaca { "" } else { " transparente" }
                    );
                    let i = a.imagem.orientar(a.orientacao);
                    let e = (f64::from(i.largura) / 230.0).max(f64::from(i.altura) / 230.0).max(1.0);
                    let i = i.reduzir((f64::from(i.largura) / e) as u32, (f64::from(i.altura) / e) as u32);
                    let png = wic::codificar(&i, wic::Saida::Png).unwrap();
                    let i = image::load_from_memory(&png).unwrap();
                    let (x, y) = (casa % colunas * lado, casa / colunas * lado);
                    imageops::overlay(&mut folha, &i, x.into(), y.into());
                }
                Err(e) => println!("{nome:<16} {como:<5} {ms:>5} ms  {e}"),
            }
            casa += 1;
        }
    }
    if let Some(s) = saida {
        folha.save(s).unwrap();
    }
}
