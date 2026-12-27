//! Contas sobre a imagem inteira: reamostrar, nitidez, traços à mão e histograma. Tudo no processador e só
//! quando pedido.

use crate::decod::Imagem;

/// Um traço de caneta, em pontos da foto em pé, já endireitada.
#[derive(Clone, Debug, PartialEq)]
pub struct Traco {
    pub pontos: Vec<(f64, f64)>,
    /// Vermelho, verde e azul.
    pub cor: [u8; 3],
    pub largura: f64,
    /// Marca-texto: deixa ver o que há embaixo.
    pub marca: bool,
    /// Uma seta no começo e no fim.
    pub pontas: [bool; 2],
}

impl Traco {
    /// As linhas que formam a seta: a do fim olha para onde o traço ia, sem contar o tremor da mão.
    fn seta(&self, no_fim: bool) -> Option<[(f64, f64); 3]> {
        let mut v = self.pontos.iter().rev().copied().collect::<Vec<_>>();
        if !no_fim {
            v.reverse();
        }
        let ponta = *v.first()?;
        let lado = self.largura * 4.0;
        let longe = |p: &&(f64, f64)| (ponta.0 - p.0).hypot(ponta.1 - p.1) >= lado;
        let de = *v.iter().find(longe).or(v.last())?;
        let angulo = (ponta.1 - de.1).atan2(ponta.0 - de.0);
        let aba = |giro: f64| {
            let (sen, cos) = (angulo + giro).sin_cos();
            (ponta.0 - cos * lado, ponta.1 - sen * lado)
        };
        (de != ponta).then(|| [aba(0.6), ponta, aba(-0.6)])
    }

    /// Cada linha a desenhar.
    fn linhas(&self) -> Vec<Vec<(f64, f64)>> {
        let setas = [false, true].into_iter().filter(|&f| self.pontas[usize::from(f)]);
        let setas = setas.filter_map(|f| self.seta(f)).map(|s| s.to_vec());
        [self.pontos.clone()].into_iter().chain(setas).collect()
    }
}

/// Reparte as linhas da imagem entre os núcleos.
pub(crate) fn por_linhas(pixels: &mut [u8], largura: usize, f: impl Fn(usize, &mut [u8]) + Sync) {
    let passo = largura * 4;
    let nucleos = std::thread::available_parallelism().map_or(1, |n| n.get()).min(8);
    let linhas = (pixels.len() / passo).div_ceil(nucleos).max(1);
    std::thread::scope(|s| {
        for (parte, faixa) in pixels.chunks_mut(linhas * passo).enumerate() {
            let f = &f;
            s.spawn(move || {
                for (n, linha) in faixa.chunks_exact_mut(passo).enumerate() {
                    f(parte * linhas + n, linha);
                }
            });
        }
    });
}

/// Imagem nova em que cada ponto vem do lugar da antiga dito por `de`, com a média dos quatro vizinhos.
fn reamostrar(i: &Imagem, (l, a): (u32, u32), de: impl Fn(f64, f64) -> (f64, f64) + Sync) -> Imagem {
    let origem = i.pixels.as_chunks::<4>().0;
    let (ol, oa) = (i.largura as usize, i.altura as usize);
    let mut pixels = vec![0; l as usize * a as usize * 4];
    por_linhas(&mut pixels, l as usize, |y, linha| {
        for (x, p) in linha.as_chunks_mut::<4>().0.iter_mut().enumerate() {
            let (sx, sy) = de(x as f64 + 0.5, y as f64 + 0.5);
            let sx = (sx - 0.5).clamp(0.0, (ol - 1) as f64);
            let sy = (sy - 0.5).clamp(0.0, (oa - 1) as f64);
            let (x0, y0) = (sx as usize, sy as usize);
            let (x1, y1) = ((x0 + 1).min(ol - 1), (y0 + 1).min(oa - 1));
            let (fx, fy) = ((sx - x0 as f64) as f32, (sy - y0 as f64) as f32);
            let v = |x: usize, y: usize| origem[y * ol + x];
            let (c00, c10, c01, c11) = (v(x0, y0), v(x1, y0), v(x0, y1), v(x1, y1));
            for k in 0..4 {
                let em_cima = f32::from(c00[k]) * (1.0 - fx) + f32::from(c10[k]) * fx;
                let embaixo = f32::from(c01[k]) * (1.0 - fx) + f32::from(c11[k]) * fx;
                p[k] = (em_cima * (1.0 - fy) + embaixo * fy + 0.5) as u8;
            }
        }
    });
    Imagem {
        largura: l,
        altura: a,
        pixels,
        opaca: i.opaca,
    }
}

/// Gira alguns graus, no sentido do relógio, e aproxima o bastante para não sobrar canto vazio.
pub fn endireitar(i: &Imagem, graus: f64) -> Imagem {
    if graus == 0.0 {
        return i.clone();
    }
    let (l, a) = (f64::from(i.largura), f64::from(i.altura));
    let (sen, cos) = graus.to_radians().sin_cos();
    let zoom = cos + sen.abs() * (l / a).max(a / l);
    reamostrar(i, (i.largura, i.altura), |x, y| {
        let (dx, dy) = ((x - l / 2.0) / zoom, (y - a / 2.0) / zoom);
        (dx * cos + dy * sen + l / 2.0, dy * cos - dx * sen + a / 2.0)
    })
}

pub fn redimensionar(i: &Imagem, l: u32, a: u32) -> Imagem {
    let (l, a) = (l.max(1), a.max(1));
    // Diminuir faz a média de todos os pontos; aumentar inventa os do meio.
    let i = i.reduzir(l.min(i.largura), a.min(i.altura));
    if (i.largura, i.altura) == (l, a) {
        return i;
    }
    let (ex, ey) = (f64::from(i.largura) / f64::from(l), f64::from(i.altura) / f64::from(a));
    reamostrar(&i, (l, a), |x, y| (x * ex, y * ey))
}

/// `forca` de -1 (desfoca) a 1. Compara cada ponto com a média dos oito vizinhos.
pub fn nitidez(i: &mut Imagem, forca: f32) {
    let (l, a) = (i.largura as usize, i.altura as usize);
    if forca == 0.0 || l < 3 || a < 3 {
        return;
    }
    let antes = i.pixels.clone();
    let forca = if forca > 0.0 { forca * 1.6 } else { forca };
    por_linhas(&mut i.pixels, l, |y, linha| {
        let antes = antes.as_chunks::<4>().0;
        let ys = [y.saturating_sub(1), y, (y + 1).min(a - 1)];
        for (x, p) in linha.as_chunks_mut::<4>().0.iter_mut().enumerate() {
            let xs = [x.saturating_sub(1), x, (x + 1).min(l - 1)];
            let mut soma = [0u32; 3];
            for y in ys {
                for x in xs {
                    let v = antes[y * l + x];
                    for k in 0..3 {
                        soma[k] += u32::from(v[k]);
                    }
                }
            }
            for k in 0..3 {
                let c = f32::from(p[k]);
                let v = c + (c - soma[k] as f32 / 9.0) * forca;
                p[k] = (v + 0.5).clamp(0.0, f32::from(p[3])) as u8;
            }
        }
    });
}

/// `escala` é o tamanho de `i` sobre o natural.
pub fn tracar(i: &mut Imagem, t: &Traco, escala: f64) {
    let raio = (t.largura * escala / 2.0).max(0.5);
    let mut linhas = t.linhas();
    for p in linhas.iter_mut().flatten() {
        *p = (p.0 * escala, p.1 * escala);
    }
    let folga = raio + 1.0;
    let (mut x1, mut y1, mut x2, mut y2) = (f64::MAX, f64::MAX, f64::MIN, f64::MIN);
    for p in linhas.iter().flatten() {
        (x1, y1) = (x1.min(p.0 - folga), y1.min(p.1 - folga));
        (x2, y2) = (x2.max(p.0 + folga), y2.max(p.1 + folga));
    }
    let limite = |v: f64, n: u32| v.clamp(0.0, f64::from(n)) as usize;
    let (x1, x2) = (limite(x1, i.largura), limite(x2.ceil(), i.largura));
    let (y1, y2) = (limite(y1, i.altura), limite(y2.ceil(), i.altura));
    if t.pontos.is_empty() || x1 >= x2 || y1 >= y2 {
        return;
    }
    // Primeiro, quanto o traço cobre de cada ponto: onde ele se cruza, a cor não soma.
    let l = x2 - x1;
    let mut cobre = vec![0f32; l * (y2 - y1)];
    let ultimo = [linhas[0][linhas[0].len() - 1]; 2];
    for s in linhas.iter().flat_map(|l| l.windows(2)).chain([&ultimo[..]]) {
        let (a, b) = (s[0], s[1]);
        let (dx, dy) = (b.0 - a.0, b.1 - a.1);
        let n = dx * dx + dy * dy;
        let faixa = |a: f64, b: f64, de: usize, ate: usize| {
            let v = |v: f64| (v.max(0.0) as usize).clamp(de, ate);
            v(a.min(b) - folga)..v((a.max(b) + folga).ceil())
        };
        for y in faixa(a.1, b.1, y1, y2) {
            for x in faixa(a.0, b.0, x1, x2) {
                let (px, py) = (x as f64 + 0.5 - a.0, y as f64 + 0.5 - a.1);
                let onde = if n > 0.0 {
                    ((px * dx + py * dy) / n).clamp(0.0, 1.0)
                } else {
                    0.0
                };
                let d = (px - dx * onde).hypot(py - dy * onde);
                let c = &mut cobre[(y - y1) * l + x - x1];
                *c = c.max((raio + 0.5 - d).clamp(0.0, 1.0) as f32);
            }
        }
    }
    let forca = if t.marca { 0.45 } else { 1.0 };
    let cor = [t.cor[2], t.cor[1], t.cor[0], 255].map(f32::from);
    for (n, linha) in cobre.chunks_exact(l).enumerate() {
        let de = ((y1 + n) * i.largura as usize + x1) * 4;
        for (p, c) in i.pixels[de..de + l * 4].as_chunks_mut::<4>().0.iter_mut().zip(linha) {
            let f = c * forca;
            for k in 0..4 {
                p[k] = (f32::from(p[k]) * (1.0 - f) + cor[k] * f + 0.5) as u8;
            }
        }
    }
}

/// O traço que passa por este ponto, o de cima primeiro.
pub fn no_ponto(tracos: &[Traco], (x, y): (f64, f64), alcance: f64) -> Option<usize> {
    tracos.iter().rposition(|t| {
        let perto = t.largura / 2.0 + alcance;
        let ultimo = t.pontos.last().map(|&p| [p; 2]);
        t.pontos.windows(2).chain(ultimo.as_ref().map(|u| &u[..])).any(|s| {
            let (dx, dy) = (s[1].0 - s[0].0, s[1].1 - s[0].1);
            let (px, py) = (x - s[0].0, y - s[0].1);
            let n = dx * dx + dy * dy;
            let onde = if n > 0.0 {
                ((px * dx + py * dy) / n).clamp(0.0, 1.0)
            } else {
                0.0
            };
            (px - dx * onde).hypot(py - dy * onde) <= perto
        })
    })
}

/// Quantos pontos há de cada tom: uma área cinza para a luz e uma de cada cor, translúcidas, com a linha do topo.
pub fn histograma(i: &Imagem, l: u32, a: u32) -> Imagem {
    let mut n = [[0f32; 256]; 4];
    for p in i.pixels.as_chunks::<4>().0.iter().filter(|p| p[3] > 0) {
        for k in 0..3 {
            n[k][usize::from(p[k])] += 1.0;
        }
        let luz = u32::from(p[0]) * 18 + u32::from(p[1]) * 183 + u32::from(p[2]) * 54;
        n[3][(luz / 255) as usize] += 1.0;
    }
    // Os dois extremos costumam ter muito mais pontos, e achatariam o resto.
    let maior = n.iter().flat_map(|c| &c[2..254]).fold(1f32, |a, &b| a.max(b));
    // Em pontos a partir de cima, com a média dos vizinhos para a curva não tremer.
    let topo = |k: usize, x: u32| {
        let tom = (x * 256 / l) as usize;
        let v = &n[k][tom.saturating_sub(1)..(tom + 2).min(256)];
        a as f32 * (1.0 - (v.iter().sum::<f32>() / v.len() as f32 / maior).min(1.0) * 0.94)
    };
    // Azul, verde, vermelho e a luz, na ordem em que se cobrem.
    const CORES: [([f32; 3], f32, f32); 4] = [
        ([240.0, 150.0, 60.0], 0.35, 1.0),
        ([80.0, 190.0, 80.0], 0.35, 1.0),
        ([80.0, 80.0, 235.0], 0.35, 1.0),
        ([140.0, 140.0, 140.0], 0.75, 0.0),
    ];
    let mut pixels = vec![0f32; l as usize * a as usize * 4];
    for k in [3, 2, 1, 0] {
        let (cor, area, linha) = CORES[k];
        for x in 0..l {
            let (y0, y1) = (topo(k, x), topo(k, (x + 1).min(l - 1)));
            // A linha cobre a subida inteira entre uma coluna e a outra.
            let (cima, baixo) = (y0.min(y1) - 0.8, y0.max(y1) + 0.8);
            for y in 0..a {
                let c = y as f32 + 0.5;
                let na_linha = ((c - cima + 0.5).min(baixo - c + 0.5)).clamp(0.0, 1.0) * linha;
                let na_area = (c - y0 + 0.5).clamp(0.0, 1.0) * area;
                let f = na_linha.max(na_area);
                let p = &mut pixels[(y * l + x) as usize * 4..][..4];
                for (v, c) in p.iter_mut().zip([cor[0], cor[1], cor[2], 255.0]) {
                    *v = *v * (1.0 - f) + c * f;
                }
            }
        }
    }
    Imagem::nova(l, a, pixels.into_iter().map(|v| (v + 0.5) as u8).collect())
}

#[cfg(test)]
mod testes {
    use super::*;

    fn lisa(l: u32, a: u32, v: u8) -> Imagem {
        Imagem::nova(l, a, [v, v, v, 255].repeat((l * a) as usize))
    }

    #[test]
    fn endireitar_nao_deixa_canto_vazio() {
        for (l, a) in [(60, 20), (20, 60), (33, 33)] {
            for g in [-45.0, -7.0, 3.5, 45.0] {
                // Com a borda de outra cor, um canto vazio a repetiria.
                let mut i = lisa(l, a, 200);
                for (n, p) in i.pixels.as_chunks_mut::<4>().0.iter_mut().enumerate() {
                    let (x, y) = (n as u32 % l, n as u32 / l);
                    if x == 0 || y == 0 || x == l - 1 || y == a - 1 {
                        *p = [0, 0, 0, 255];
                    }
                }
                let r = endireitar(&i, g);
                assert_eq!((r.largura, r.altura), (l, a));
                let pretos = r.pixels.as_chunks::<4>().0.iter().filter(|p| p[0] < 50).count();
                assert!(pretos <= 24, "{l}x{a} em {g}: {pretos}");
            }
        }
    }

    #[test]
    fn redimensiona_para_os_dois_lados() {
        let i = lisa(10, 6, 90);
        for t in [(5, 3), (20, 12), (5, 12), (1, 1)] {
            let r = redimensionar(&i, t.0, t.1);
            assert_eq!((r.largura, r.altura), t);
            assert!(r.pixels.as_chunks::<4>().0.iter().all(|p| *p == [90, 90, 90, 255]));
        }
    }

    #[test]
    fn nitidez_so_mexe_nas_bordas() {
        let mut i = lisa(9, 9, 120);
        nitidez(&mut i, 1.0);
        assert_eq!(i, lisa(9, 9, 120));
        i.pixels[(4 * 9 + 4) * 4] = 160;
        let mut mais = i.clone();
        nitidez(&mut mais, 1.0);
        nitidez(&mut i, -1.0);
        assert!(mais.pixels[160] > 160 && i.pixels[160] < 160);
    }

    #[test]
    fn traco_pinta_e_e_achado() {
        let mut i = lisa(40, 20, 255);
        let mut t = Traco {
            pontos: vec![(20.0, 20.0), (60.0, 20.0), (20.0, 20.0)],
            cor: [255, 0, 0],
            largura: 8.0,
            marca: false,
            pontas: [false; 2],
        };
        tracar(&mut i, &t, 0.5);
        let p = |i: &Imagem, x: usize, y: usize| i.pixels.as_chunks::<4>().0[y * 40 + x];
        assert_eq!(p(&i, 20, 10), [0, 0, 255, 255]);
        assert_eq!(p(&i, 20, 15), [255; 4]);
        // O marca-texto passa duas vezes no mesmo lugar sem escurecer mais.
        t.marca = true;
        let mut m = lisa(40, 20, 255);
        tracar(&mut m, &t, 0.5);
        assert_eq!(p(&m, 20, 10), [140, 140, 255, 255]);
        assert_eq!(no_ponto(std::slice::from_ref(&t), (40.0, 23.0), 0.0), Some(0));
        assert_eq!(no_ponto(&[t.clone()], (40.0, 40.0), 0.0), None);
        // Fora da imagem, ou um ponto só, não quebra.
        t.pontos = vec![(-500.0, 9000.0)];
        tracar(&mut m, &t, 1.0);
    }

    #[test]
    fn setas_apontam_para_onde_o_traco_vai() {
        let t = Traco {
            pontos: vec![(0.0, 0.0), (50.0, 0.0), (100.0, 0.0)],
            cor: [0; 3],
            largura: 5.0,
            marca: false,
            pontas: [true, true],
        };
        let v = t.linhas();
        assert_eq!((v.len(), v[1][1], v[2][1]), (3, (0.0, 0.0), (100.0, 0.0)));
        assert!(v[1][0].0 > 10.0 && v[2][0].0 < 90.0 && v[2][0].1 == -v[2][2].1);
        // Um ponto só não tem direção.
        let ponto = Traco {
            pontos: vec![(5.0, 5.0)],
            ..t
        };
        assert_eq!(ponto.linhas().len(), 1);
        tracar(&mut lisa(10, 10, 0), &ponto, 1.0);
    }
}
