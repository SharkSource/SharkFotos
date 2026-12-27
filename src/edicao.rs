//! Recorte, giro, luz e cor. A prévia e o arquivo gravado passam pelas mesmas contas.

use crate::decod::{self, Falha, Imagem, Orientacao, Regiao, Tipo, wic};
use crate::desenho::{self, Traco};
use crate::giro;
use crate::recorte::Quadro;
use std::fs;
use std::path::{Path, PathBuf};

/// Cada valor vai de -100 a 100; zero não muda nada.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Ajustes {
    pub brilho: f32,
    pub exposicao: f32,
    pub contraste: f32,
    pub realces: f32,
    pub sombras: f32,
    pub saturacao: f32,
    pub calor: f32,
    pub matiz: f32,
    pub nitidez: f32,
    pub vinheta: f32,
    /// Tinge o resultado de azul ou de sépia, mesmo sem cor nenhuma. Só os filtros usam.
    pub tom: f32,
}

/// Filtros prontos: são só ajustes com nome.
pub const FILTROS: [(&str, Ajustes); 16] = {
    const N: Ajustes = Ajustes {
        brilho: 0.0,
        exposicao: 0.0,
        contraste: 0.0,
        realces: 0.0,
        sombras: 0.0,
        saturacao: 0.0,
        calor: 0.0,
        matiz: 0.0,
        nitidez: 0.0,
        vinheta: 0.0,
        tom: 0.0,
    };
    [
        ("Original", N),
        (
            "Intenso",
            Ajustes {
                contraste: 18.0,
                saturacao: 34.0,
                ..N
            },
        ),
        (
            "Dourado",
            Ajustes {
                calor: 26.0,
                saturacao: 8.0,
                brilho: 4.0,
                ..N
            },
        ),
        (
            "Irradiar",
            Ajustes {
                brilho: 18.0,
                sombras: 20.0,
                saturacao: 14.0,
                ..N
            },
        ),
        (
            "Contraste quente",
            Ajustes {
                contraste: 26.0,
                calor: 14.0,
                saturacao: -10.0,
                ..N
            },
        ),
        (
            "Calmo",
            Ajustes {
                contraste: -14.0,
                sombras: 20.0,
                saturacao: -46.0,
                brilho: 8.0,
                ..N
            },
        ),
        (
            "Luz fria",
            Ajustes {
                calor: -14.0,
                brilho: 10.0,
                ..N
            },
        ),
        (
            "Frio Vívido",
            Ajustes {
                calor: -24.0,
                saturacao: 34.0,
                contraste: 12.0,
                ..N
            },
        ),
        (
            "Frio Dramático",
            Ajustes {
                calor: -28.0,
                saturacao: 30.0,
                contraste: 36.0,
                sombras: -10.0,
                ..N
            },
        ),
        (
            "Preto e Branco",
            Ajustes {
                saturacao: -100.0,
                contraste: 8.0,
                ..N
            },
        ),
        (
            "Preto e Branco Frio",
            Ajustes {
                saturacao: -100.0,
                tom: -40.0,
                ..N
            },
        ),
        (
            "Preto e Branco Quente",
            Ajustes {
                saturacao: -100.0,
                tom: 60.0,
                ..N
            },
        ),
        (
            "Contraste P&B",
            Ajustes {
                saturacao: -100.0,
                contraste: 62.0,
                ..N
            },
        ),
        (
            "Calor",
            Ajustes {
                calor: 14.0,
                contraste: 40.0,
                saturacao: -8.0,
                sombras: -14.0,
                ..N
            },
        ),
        (
            "Filme",
            Ajustes {
                matiz: -34.0,
                contraste: 22.0,
                brilho: 12.0,
                saturacao: 12.0,
                ..N
            },
        ),
        (
            "Vintage",
            Ajustes {
                calor: 30.0,
                matiz: -16.0,
                contraste: -20.0,
                saturacao: -24.0,
                tom: 30.0,
                ..N
            },
        ),
    ]
};

/// Tudo o que foi mudado em uma foto.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Edicao {
    /// Em `FILTROS`. Os ajustes vêm depois dele.
    pub filtro: usize,
    pub ajustes: Ajustes,
    /// Quartos de volta e espelho, sobre a orientação do arquivo.
    pub orientacao: Orientacao,
    /// Graus para endireitar, de -45 a 45.
    pub angulo: f64,
    /// Em pontos da foto já girada; nada é a foto inteira.
    pub recorte: Option<Quadro>,
    pub tracos: Vec<Traco>,
}

impl Ajustes {
    /// Uma tabela por canal, na ordem azul, verde e vermelho.
    fn tabelas(&self) -> [[f32; 256]; 3] {
        let ganho = 2f32.powf(self.exposicao / 100.0 * 1.5);
        let contraste = self.contraste / 100.0;
        // Calor puxa do azul para o vermelho, e matiz, do verde para o rosa.
        let (c, m) = (self.calor / 100.0 * 0.22, self.matiz / 100.0 * 0.16);
        let canais = [1.0 - c + m * 0.5, 1.0 - m, 1.0 + c + m * 0.5];
        canais.map(|canal| {
            std::array::from_fn(|i| {
                let mut v = i as f32 / 255.0;
                // O ganho vale na luz, e não no valor gravado, que já tem a curva do sRGB.
                v = (v.powf(2.2) * ganho * canal).max(0.0).powf(1.0 / 2.2);
                // O brilho move os meios-tons e deixa o preto e o branco no lugar.
                v = v.powf(2f32.powf(-self.brilho / 100.0));
                // Os realces agem na metade clara e as sombras, na escura, sem degrau entre elas.
                let claro = v.min(1.0);
                v += self.realces / 100.0 * 0.5 * claro * claro * (1.0 - claro) * 1.6;
                v += self.sombras / 100.0 * 0.5 * claro * (1.0 - claro) * (1.0 - claro) * 1.6;
                let v = v.clamp(0.0, 1.0);
                // Uma curva em S mistura-se à reta; com contraste negativo, a reta achata.
                let s = v * v * (3.0 - 2.0 * v);
                if contraste >= 0.0 {
                    v + (s - v) * contraste * 1.4
                } else {
                    0.5 + (v - 0.5) * (1.0 + contraste * 0.7)
                }
            })
        })
    }

    /// `area` é o pedaço que vai ficar, em pontos de `i` (x, y, largura e altura): a vinheta segue os cantos
    /// dele. Sem área, vale a imagem toda.
    pub fn aplicar(&self, i: &mut Imagem, area: Option<[f32; 4]>) {
        if *self == Self::default() {
            return;
        }
        let tabelas = self.tabelas();
        let saturacao = 1.0 + self.saturacao / 100.0;
        let vinheta = self.vinheta / 100.0 * 0.85;
        let (l, a) = (i.largura as usize, i.altura as usize);
        let opaca = i.opaca;
        let tom = self.tom / 100.0 * 0.25;
        let tons = [1.0 - tom, 1.0 - tom.abs() * 0.15, 1.0 + tom.min(0.0)];
        // Distância até o centro, ao quadrado: 1 nos cantos.
        let [ax, ay, al, aa] = area.unwrap_or([0.0, 0.0, l as f32, a as f32]);
        let longe = |p: usize, de: f32, n: f32| {
            let d = ((p as f32 + 0.5 - de) / n * 2.0 - 1.0).clamp(-1.0, 1.0);
            d * d / 2.0
        };
        desenho::por_linhas(&mut i.pixels, l, |n, linha| {
            let y = longe(n, ay, aa);
            for (x, p) in linha.as_chunks_mut::<4>().0.iter_mut().enumerate() {
                if p[3] == 0 {
                    continue;
                }
                let alfa = f32::from(p[3]);
                // As contas são sobre a cor inteira, sem a transparência.
                let cor = |v: u8| {
                    if opaca {
                        v
                    } else {
                        (f32::from(v) * 255.0 / alfa + 0.5).min(255.0) as u8
                    }
                };
                let c = [0, 1, 2].map(|k| tabelas[k][usize::from(cor(p[k]))]);
                let cinza = c[0] * 0.0722 + c[1] * 0.7152 + c[2] * 0.2126;
                let d = longe(x, ax, al) + y;
                let f = (1.0 - vinheta * d * d) * if opaca { 255.0 } else { alfa };
                for k in 0..3 {
                    let v = (cinza + (c[k] - cinza) * saturacao) * tons[k];
                    p[k] = (v.max(0.0) * f + 0.5).min(alfa) as u8;
                }
            }
        });
    }
}

impl Edicao {
    pub fn vazia(&self) -> bool {
        *self == Self::default()
    }

    /// A foto com tudo menos o corte, que na prévia é só o quadro sobre ela. `i` está em pé, na orientação do
    /// arquivo, e `escala` é o tamanho dela sobre o natural.
    fn sem_corte(&self, i: Imagem, escala: f64) -> Imagem {
        let mut i = i.orientar(self.orientacao);
        if self.angulo != 0.0 {
            i = desenho::endireitar(&i, self.angulo);
        }
        let area = self
            .recorte
            .map(|q| [q.x, q.y, q.largura, q.altura].map(|v| (v * escala) as f32));
        FILTROS[self.filtro].1.aplicar(&mut i, area);
        self.ajustes.aplicar(&mut i, area);
        desenho::nitidez(&mut i, self.ajustes.nitidez / 100.0);
        for t in &self.tracos {
            desenho::tracar(&mut i, t, escala);
        }
        i
    }

    /// `i` como está no arquivo, reduzida para a tela. O resultado já sai em pé.
    pub fn previa(&self, i: &Imagem, natural: (u32, u32), do_arquivo: Orientacao) -> Imagem {
        let escala = f64::from(i.largura) / f64::from(natural.0);
        self.sem_corte(i.clone().orientar(do_arquivo), escala)
    }

    pub fn aplicar(&self, i: Imagem) -> Imagem {
        let i = self.sem_corte(i, 1.0);
        let Some(q) = self.recorte else { return i };
        let x = (q.x.round() as u32).min(i.largura - 1);
        let y = (q.y.round() as u32).min(i.altura - 1);
        i.recortar(Regiao {
            x,
            y,
            largura: (q.largura.round() as u32).clamp(1, i.largura - x),
            altura: (q.altura.round() as u32).clamp(1, i.altura - y),
        })
    }

    /// Um quarto de volta no sentido do relógio, com o que já foi marcado. `foto` é o tamanho em pé de antes.
    pub fn girar(&mut self, foto: (f64, f64)) {
        self.orientacao = self.orientacao.girar(1);
        self.recorte = self.recorte.map(|q| q.girado(foto));
        self.mover_tracos(|(x, y)| (foto.1 - y, x));
    }

    pub fn espelhar(&mut self, foto: (f64, f64)) {
        self.orientacao = self.orientacao.espelhar();
        // Visto no espelho, o mesmo ângulo pende para o outro lado.
        self.angulo = -self.angulo;
        self.recorte = self.recorte.map(|q| q.espelhado(foto));
        self.mover_tracos(|(x, y)| (foto.0 - x, y));
    }

    fn mover_tracos(&mut self, f: impl Fn((f64, f64)) -> (f64, f64)) {
        for p in self.tracos.iter_mut().flat_map(|t| &mut t.pontos) {
            *p = f(*p);
        }
    }
}

/// Onde gravar uma edição.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Destino {
    Copia,
    Original,
}

/// O formato de saída de cada tipo e se ele pode ficar no lugar do original.
pub(crate) fn saida(tipo: Tipo, opaca: bool) -> (wic::Saida, &'static str, bool) {
    match tipo {
        Tipo::Jpeg => (wic::Saida::Jpeg(0.94), "jpg", true),
        Tipo::Png => (wic::Saida::Png, "png", true),
        Tipo::Tiff => (wic::Saida::Tiff, "tif", true),
        Tipo::Bmp if opaca => (wic::Saida::Bmp, "bmp", true),
        _ if opaca => (wic::Saida::Jpeg(0.94), "jpg", false),
        _ => (wic::Saida::Png, "png", false),
    }
}

/// Se a edição pode substituir o arquivo. Os outros formatos só ganham uma cópia.
pub fn substitui(tipo: Tipo) -> bool {
    matches!(tipo, Tipo::Jpeg | Tipo::Png | Tipo::Tiff | Tipo::Bmp)
}

/// Grava a foto editada, no tamanho original, e devolve onde ela ficou.
pub fn gravar(caminho: &Path, e: &Edicao, destino: Destino) -> Result<PathBuf, String> {
    let a = crate::visor::proteger(|| decod::abrir(caminho, None)).map_err(|f: Falha| f.to_string())?;
    let i = e.aplicar(a.imagem.orientar(a.orientacao));
    let (em, extensao, mesma) = saida(a.tipo, i.opaca);
    let original = (destino == Destino::Original && mesma).then_some(caminho);
    if destino == Destino::Original && original.is_none() {
        return Err("este formato só pode ser gravado como cópia".into());
    }
    let pasta = caminho.parent().ok_or("a foto não está em uma pasta")?;
    // Grava ao lado e só então põe no lugar: uma falha no meio não estraga a original.
    let rascunho = pasta.join(format!(".sharkfotos-{}.tmp", std::process::id()));
    let gravou = wic::gravar(&rascunho, &i, em, Some(caminho)).map_err(|e| e.message());
    let r = gravou.and_then(|()| match original {
        Some(o) => giro::trocar(&rascunho, o)
            .map(|()| o.to_path_buf())
            .map_err(|e| e.to_string()),
        None => por_na_copia(&rascunho, caminho, "editada", extensao),
    });
    if r.is_err() {
        _ = fs::remove_file(&rascunho);
    }
    r
}

/// Escolhe um nome livre, sem nunca escrever por cima de outro arquivo.
pub(crate) fn por_na_copia(rascunho: &Path, original: &Path, marca: &str, extensao: &str) -> Result<PathBuf, String> {
    let nome = original.file_stem().unwrap_or_default().to_string_lossy();
    for n in 1..1000 {
        let numero = if n == 1 { String::new() } else { format!(" {n}") };
        let novo = original.with_file_name(format!("{nome} ({marca}{numero}).{extensao}"));
        // Criar falha se já existir, mesmo que outro programa o crie neste instante.
        match fs::File::create_new(&novo) {
            Ok(f) => {
                drop(f);
                return fs::rename(rascunho, &novo).map(|()| novo.clone()).map_err(|e| {
                    _ = fs::remove_file(&novo);
                    e.to_string()
                });
            }
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
            Err(e) => return Err(e.to_string()),
        }
    }
    Err("há cópias demais desta foto na pasta".into())
}

#[cfg(test)]
mod testes {
    use super::*;

    fn cinza() -> Imagem {
        Imagem::nova(16, 16, (0..=255u8).flat_map(|v| [v, v, v, 255]).collect())
    }

    #[test]
    fn neutro_nao_muda_e_filtros_nao_estouram() {
        let mut i = cinza();
        Ajustes::default().aplicar(&mut i, None);
        assert_eq!(i, cinza());
        // Cada valor extremo mantém a ordem dos tons e a transparência.
        for (nome, a) in FILTROS {
            let mut i = cinza();
            Ajustes { vinheta: 0.0, ..a }.aplicar(&mut i, None);
            let verdes: Vec<u8> = i.pixels.iter().skip(1).step_by(4).copied().collect();
            assert!(verdes.is_sorted(), "{nome}: {verdes:?}");
        }
        let mut i = Imagem::nova(1, 1, vec![10, 20, 30, 40]);
        Ajustes {
            exposicao: 100.0,
            ..Default::default()
        }
        .aplicar(&mut i, None);
        assert!(i.pixels[..3].iter().all(|&c| c <= 40) && i.pixels[3] == 40);
    }

    #[test]
    fn direcoes_dos_ajustes() {
        let com = |a: Ajustes| {
            let mut i = Imagem::nova(1, 1, vec![60, 110, 160, 255]);
            a.aplicar(&mut i, None);
            i.pixels
        };
        let n = Ajustes::default();
        assert!(com(Ajustes { exposicao: 40.0, ..n })[1] > 110);
        assert!(com(Ajustes { sombras: 60.0, ..n })[0] > 60);
        assert!(com(Ajustes { realces: -60.0, ..n })[2] < 160);
        let q = com(Ajustes { calor: 50.0, ..n });
        assert!(q[2] > 160 && q[0] < 60);
        let pb = com(Ajustes { saturacao: -100.0, ..n });
        assert!(pb[0] == pb[1] && pb[1] == pb[2]);
    }

    #[test]
    fn previa_igual_ao_gravado() {
        let i = Imagem::nova(8, 4, (0..32u8).flat_map(|v| [v * 7, 90, 200 - v, 255]).collect());
        let traco = Traco {
            pontos: vec![(1.0, 1.0), (3.0, 3.0)],
            cor: [9, 9, 250],
            largura: 1.0,
            marca: true,
            pontas: [true, false],
        };
        for n in 1..=8 {
            let (arquivo, extra) = (Orientacao::do_exif(n), Orientacao::do_exif(9 - n));
            let total = arquivo.depois(extra);
            assert_eq!(i.clone().orientar(arquivo).orientar(extra), i.clone().orientar(total));
            let e = Edicao {
                filtro: 11,
                ajustes: Ajustes {
                    vinheta: 80.0,
                    exposicao: 20.0,
                    nitidez: 40.0,
                    ..Default::default()
                },
                orientacao: extra,
                angulo: 4.0,
                recorte: Some(Quadro {
                    x: 1.0,
                    y: 1.0,
                    largura: 2.0,
                    altura: 3.0,
                }),
                tracos: vec![traco.clone()],
            };
            let r = Regiao {
                x: 1,
                y: 1,
                largura: 2,
                altura: 3,
            };
            let previa = e.previa(&i, (8, 4), arquivo).recortar(r);
            assert_eq!(previa, e.aplicar(i.clone().orientar(arquivo)), "Exif {n}");
        }
    }

    #[test]
    fn girar_leva_tudo_junto() {
        let i = Imagem::nova(8, 4, (0..32u8).flat_map(|v| [v * 7, 90, 200 - v, 255]).collect());
        let mut e = Edicao {
            recorte: Some(Quadro {
                x: 1.0,
                y: 0.0,
                largura: 5.0,
                altura: 3.0,
            }),
            tracos: vec![Traco {
                pontos: vec![(2.0, 1.0), (4.0, 2.0)],
                cor: [255; 3],
                largura: 2.0,
                marca: false,
                pontas: [false; 2],
            }],
            ..Default::default()
        };
        let antes = e.aplicar(i.clone());
        e.girar((8.0, 4.0));
        assert_eq!(
            e.aplicar(i.clone()),
            antes.clone().orientar(Orientacao::default().girar(1))
        );
        e.espelhar((4.0, 8.0));
        let o = Orientacao::default().girar(1).espelhar();
        assert_eq!(e.aplicar(i), antes.orientar(o));
    }

    #[test]
    fn grava_copia_e_original() {
        let p = std::env::temp_dir().join(format!("sharkfotos-edicao-{}", std::process::id()));
        fs::create_dir_all(&p).unwrap();
        let foto = p.join("a.png");
        let i = Imagem::nova(4, 2, (0..8u8).flat_map(|v| [v, 0, 0, 255]).collect());
        wic::gravar(&foto, &i, wic::Saida::Png, None).unwrap();
        let antes = fs::read(&foto).unwrap();
        let q = Quadro {
            x: 1.0,
            y: 0.0,
            largura: 1.0,
            altura: 4.0,
        };
        let e = Edicao {
            orientacao: Orientacao::do_exif(6),
            recorte: Some(q),
            ..Default::default()
        };
        let c1 = gravar(&foto, &e, Destino::Copia).unwrap();
        let c2 = gravar(&foto, &e, Destino::Copia).unwrap();
        assert_eq!(c1.file_name().unwrap(), "a (editada).png");
        assert_eq!(c2.file_name().unwrap(), "a (editada 2).png");
        assert_eq!(fs::read(&foto).unwrap(), antes);
        let azuis = |p: &Path| -> Vec<u8> {
            decod::abrir(p, None)
                .unwrap()
                .imagem
                .pixels
                .iter()
                .step_by(4)
                .copied()
                .collect()
        };
        assert_eq!(azuis(&c1), [0, 1, 2, 3]);
        assert_eq!(gravar(&foto, &e, Destino::Original).unwrap(), foto);
        assert_eq!(azuis(&foto), [0, 1, 2, 3]);
        assert_eq!(fs::read_dir(&p).unwrap().count(), 3, "sobrou um rascunho");
        fs::remove_dir_all(p).unwrap();
    }

    #[test]
    fn dados_da_camera_e_giro_sem_recomprimir() {
        let p = std::env::temp_dir().join(format!("sharkfotos-giro-{}.jpg", std::process::id()));
        let i = Imagem::nova(64, 32, vec![200; 64 * 32 * 4]);
        wic::gravar(&p, &i, wic::Saida::Jpeg(0.9), None).unwrap();
        let o = Orientacao::do_exif(6);
        let antes = decod::abrir(&p, None).unwrap();
        // Na primeira vez não há Exif, e na segunda há.
        for o in [Orientacao::do_exif(3), o] {
            giro::gravar(&p, Tipo::Jpeg, o).unwrap();
            let a = decod::abrir(&p, None).unwrap();
            assert_eq!((a.orientacao, a.imagem.pixels == antes.imagem.pixels), (o, true));
        }
        // A cópia editada sai em pé, sem repetir o giro.
        let c = gravar(&p, &Edicao::default(), Destino::Copia).unwrap();
        let a = decod::abrir(&c, None).unwrap();
        assert_eq!((a.natural, a.orientacao), ((32, 64), Orientacao::default()));
        fs::remove_file(p).unwrap();
        fs::remove_file(c).unwrap();
    }
}
