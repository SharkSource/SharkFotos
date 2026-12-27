//! Abre qualquer foto já no tamanho em que ela vai aparecer.
//!
//! O WIC, do Windows, vem primeiro: reduz a imagem enquanto lê, sem passar pelo tamanho inteiro. O que ele
//! não conhece, ou só conhece com uma extensão da Store que pode faltar, cai nos decodificadores em Rust.

mod cor;
mod outros;
mod psd;
mod raw;
mod tipo;
pub mod wic;

pub use tipo::{EXTENSOES, RASCUNHO, Tipo, e_foto};

use std::fmt;
use std::path::Path;

/// Pontos em BGRA de 8 bits, sRGB, com a cor já multiplicada pela transparência.
#[derive(Clone, PartialEq)]
pub struct Imagem {
    pub largura: u32,
    pub altura: u32,
    pub pixels: Vec<u8>,
    pub opaca: bool,
}

impl fmt::Debug for Imagem {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Imagem {}x{}", self.largura, self.altura)
    }
}

/// Como girar o que está no arquivo para a foto ficar em pé: primeiro espelha na horizontal, depois dá
/// `giros` quartos de volta no sentido do relógio.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Orientacao {
    pub giros: u8,
    pub espelho: bool,
}

impl Orientacao {
    /// Do número gravado no Exif, de 1 a 8.
    pub fn do_exif(n: u16) -> Self {
        let (giros, espelho) = match n {
            2 => (0, true),
            3 => (2, false),
            4 => (2, true),
            5 => (3, true),
            6 => (1, false),
            7 => (1, true),
            8 => (3, false),
            _ => (0, false),
        };
        Self { giros, espelho }
    }

    pub fn para_exif(self) -> u16 {
        (1..=8).find(|&n| Self::do_exif(n) == self).unwrap_or(1)
    }

    /// Troca largura e altura.
    pub fn deitada(self) -> bool {
        self.giros % 2 == 1
    }

    pub fn tamanho(self, (l, a): (u32, u32)) -> (u32, u32) {
        if self.deitada() { (a, l) } else { (l, a) }
    }

    /// Mais `n` quartos de volta no sentido do relógio.
    pub fn girar(self, n: u8) -> Self {
        Self {
            giros: (self.giros + n) % 4,
            ..self
        }
    }

    /// Espelha o que está à vista, da esquerda para a direita.
    pub fn espelhar(self) -> Self {
        Self {
            giros: (4 - self.giros) % 4,
            espelho: !self.espelho,
        }
    }

    /// Esta orientação seguida de outra, aplicada ao que já está à vista.
    pub fn depois(self, o: Self) -> Self {
        let base = if o.espelho { self.espelhar() } else { self };
        base.girar(o.giros)
    }

    /// Leva um ponto do arquivo, de tamanho `(l, a)`, ao lugar dele na foto em pé.
    pub fn ponto(self, (x, y): (f64, f64), (l, a): (f64, f64)) -> (f64, f64) {
        let x = if self.espelho { l - x } else { x };
        match self.giros {
            1 => (a - y, x),
            2 => (l - x, a - y),
            3 => (y, l - x),
            _ => (x, y),
        }
    }

    /// O caminho contrário de `ponto`; `(l, a)` continua sendo o tamanho no arquivo.
    pub fn ponto_no_arquivo(self, (x, y): (f64, f64), (l, a): (f64, f64)) -> (f64, f64) {
        let (x, y) = match self.giros {
            1 => (y, a - x),
            2 => (l - x, a - y),
            3 => (l - y, x),
            _ => (x, y),
        };
        (if self.espelho { l - x } else { x }, y)
    }
}

/// Retângulo em pontos do arquivo.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Regiao {
    pub x: u32,
    pub y: u32,
    pub largura: u32,
    pub altura: u32,
}

impl Regiao {
    pub fn inteira((largura, altura): (u32, u32)) -> Self {
        Self {
            x: 0,
            y: 0,
            largura,
            altura,
        }
    }

    pub fn contem(&self, o: &Self) -> bool {
        self.x <= o.x
            && self.y <= o.y
            && self.x + self.largura >= o.x + o.largura
            && self.y + self.altura >= o.y + o.altura
    }

    /// O mesmo retângulo depois de a imagem mudar de tamanho; nunca vazio nem fora dela.
    fn escalar(&self, e: f64, (l, a): (u32, u32)) -> Self {
        let x = ((f64::from(self.x) * e).floor() as u32).min(l - 1);
        let y = ((f64::from(self.y) * e).floor() as u32).min(a - 1);
        let ate = |de: u32, n: u32, max: u32| ((f64::from(de + n) * e).ceil() as u32).min(max);
        Self {
            x,
            y,
            largura: ate(self.x, self.largura, l).saturating_sub(x).max(1),
            altura: ate(self.y, self.altura, a).saturating_sub(y).max(1),
        }
    }
}

/// Uma foto aberta. Os pontos estão como no arquivo; quem mostra aplica a orientação.
#[derive(Clone, Debug)]
pub struct Aberta {
    pub imagem: Imagem,
    /// Tamanho no arquivo, antes de reduzir e de girar.
    pub natural: (u32, u32),
    pub orientacao: Orientacao,
    pub tipo: Tipo,
    /// Desenho sem tamanho próprio: pode ser refeito maior sem perder nitidez.
    pub vetorial: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Falha {
    /// O arquivo sumiu ou não pôde ser lido.
    Leitura(String),
    /// Nenhum decodificador entendeu o conteúdo.
    Formato(String),
}

impl fmt::Display for Falha {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Leitura(m) => write!(f, "Não foi possível ler o arquivo: {m}"),
            Self::Formato(m) => write!(f, "Não foi possível abrir esta imagem: {m}"),
        }
    }
}

pub type Resultado<T> = Result<T, Falha>;

fn formato(m: impl fmt::Display) -> Falha {
    Falha::Formato(m.to_string())
}

/// Acima disto, em pontos, a memória pedida já não é razoável: é defeito ou armadilha.
const MAXIMO: u64 = 1 << 30;

fn conferir(l: u32, a: u32) -> Resultado<()> {
    if l == 0 || a == 0 || u64::from(l) * u64::from(a) > MAXIMO {
        return Err(Falha::Formato(format!("tamanho inválido ({l}x{a})")));
    }
    Ok(())
}

/// O que se quer de um arquivo.
#[derive(Clone, Copy, Debug)]
pub(crate) enum Pedido {
    /// Inteira, para caber na caixa depois de girada; nunca aumenta.
    Caber(Option<(u32, u32)>),
    /// Só um pedaço, com a imagem toda nesta escala.
    Pedaco(Regiao, f64),
}

impl Pedido {
    /// Tamanho da imagem toda e o pedaço dela, já nessa escala.
    fn medir(self, natural: (u32, u32), o: Orientacao) -> ((u32, u32), Regiao) {
        let em = |e: f64| {
            let lado = |n: u32| ((f64::from(n) * e).round() as u32).max(1);
            (lado(natural.0), lado(natural.1))
        };
        match self {
            Self::Caber(None) => (natural, Regiao::inteira(natural)),
            Self::Caber(Some((l, a))) => {
                let n = o.tamanho(natural);
                let e = (f64::from(l.max(1)) / f64::from(n.0)).min(f64::from(a.max(1)) / f64::from(n.1));
                let t = em(e.min(1.0));
                (t, Regiao::inteira(t))
            }
            Self::Pedaco(r, e) => {
                let t = em(e);
                (t, r.escalar(e, t))
            }
        }
    }
}

/// Abre a foto inteira, reduzida para caber em `caixa` quando ela é dada.
pub fn abrir(caminho: &Path, caixa: Option<(u32, u32)>) -> Resultado<Aberta> {
    ler(caminho, Pedido::Caber(caixa))
}

/// Abre só um pedaço, para mostrar os detalhes de uma foto ampliada. `escala` é a da foto toda.
pub fn pedaco(caminho: &Path, regiao: Regiao, escala: f64) -> Resultado<Imagem> {
    ler(caminho, Pedido::Pedaco(regiao, escala)).map(|a| a.imagem)
}

/// Como `abrir`, mas sem o WIC: é o que acontece em um Windows sem as extensões da Store.
pub fn abrir_so_em_rust(caminho: &Path, caixa: Option<(u32, u32)>) -> Resultado<Aberta> {
    let tipo = Tipo::descobrir(caminho).map_err(|e| Falha::Leitura(e.to_string()))?;
    outros::ler(caminho, Pedido::Caber(caixa), tipo)
}

fn ler(caminho: &Path, p: Pedido) -> Resultado<Aberta> {
    let tipo = Tipo::descobrir(caminho).map_err(|e| Falha::Leitura(e.to_string()))?;
    match tipo {
        Tipo::Raw => raw::ler(caminho, p).or_else(|_| wic::ler(caminho, p, tipo)),
        t if t.do_wic() => wic::ler(caminho, p, t).or_else(|e| match outros::ler(caminho, p, t) {
            Err(Falha::Leitura(m)) => Err(Falha::Leitura(m)),
            // O motivo do Windows costuma ser o mais claro.
            Err(_) => Err(e),
            certo => certo,
        }),
        t => outros::ler(caminho, p, t).or_else(|e| wic::ler(caminho, p, t).map_err(|_| e)),
    }
}

impl Imagem {
    pub fn nova(largura: u32, altura: u32, pixels: Vec<u8>) -> Self {
        debug_assert_eq!(pixels.len(), largura as usize * altura as usize * 4);
        let opaca = pixels.as_chunks::<4>().0.iter().all(|p| p[3] == 255);
        Self {
            largura,
            altura,
            pixels,
            opaca,
        }
    }

    fn passo(&self) -> usize {
        self.largura as usize * 4
    }

    pub fn recortar(&self, r: Regiao) -> Self {
        let (de, n) = (r.x as usize * 4, r.largura as usize * 4);
        let mut pixels = Vec::with_capacity(n * r.altura as usize);
        for linha in self
            .pixels
            .chunks_exact(self.passo())
            .skip(r.y as usize)
            .take(r.altura as usize)
        {
            pixels.extend_from_slice(&linha[de..de + n]);
        }
        Self {
            largura: r.largura,
            altura: r.altura,
            pixels,
            opaca: self.opaca,
        }
    }

    /// Diminui fazendo a média da área de cada ponto. Só para reduzir.
    pub fn reduzir(&self, largura: u32, altura: u32) -> Self {
        let (largura, altura) = (largura.clamp(1, self.largura), altura.clamp(1, self.altura));
        if (largura, altura) == (self.largura, self.altura) {
            return self.clone();
        }
        let colunas = pesos(self.largura, largura);
        let linhas = pesos(self.altura, altura);
        let mut pixels = vec![0; largura as usize * altura as usize * 4];
        let nucleos = std::thread::available_parallelism().map_or(1, |n| n.get()).min(8);
        let por_parte = (altura as usize).div_ceil(nucleos);
        std::thread::scope(|s| {
            let partes = pixels.chunks_mut(por_parte * largura as usize * 4);
            for (saida, linhas) in partes.zip(linhas.chunks(por_parte)) {
                let colunas = &colunas;
                s.spawn(move || self.reduzir_faixa(saida, linhas, colunas));
            }
        });
        Self {
            largura,
            altura,
            pixels,
            opaca: self.opaca,
        }
    }

    fn reduzir_faixa(&self, saida: &mut [u8], linhas: &[(usize, Vec<f32>)], colunas: &[(usize, Vec<f32>)]) {
        let mut soma = vec![[0f32; 4]; colunas.len()];
        for (destino, (y, pesos_y)) in saida.chunks_exact_mut(colunas.len() * 4).zip(linhas) {
            soma.fill([0.0; 4]);
            for (i, py) in pesos_y.iter().enumerate() {
                let linha = self.pixels[(y + i) * self.passo()..][..self.passo()].as_chunks::<4>().0;
                for (s, (x, pesos_x)) in soma.iter_mut().zip(colunas) {
                    for (p, px) in linha[*x..].iter().zip(pesos_x) {
                        for c in 0..4 {
                            s[c] += f32::from(p[c]) * px * py;
                        }
                    }
                }
            }
            for (d, s) in destino.as_chunks_mut::<4>().0.iter_mut().zip(&soma) {
                *d = s.map(|v| (v + 0.5) as u8);
            }
        }
    }

    /// Deixa a foto em pé.
    pub fn orientar(self, o: Orientacao) -> Self {
        if o == Orientacao::default() {
            return self;
        }
        let (l, a) = (self.largura as usize, self.altura as usize);
        let (largura, altura) = o.tamanho((self.largura, self.altura));
        let mut pixels = vec![0; self.pixels.len()];
        let origem = self.pixels.as_chunks::<4>().0;
        let destino = pixels.as_chunks_mut::<4>().0;
        for y in 0..altura as usize {
            for x in 0..largura as usize {
                let (mut ox, oy) = match o.giros {
                    1 => (y, a - 1 - x),
                    2 => (l - 1 - x, a - 1 - y),
                    3 => (l - 1 - y, x),
                    _ => (x, y),
                };
                if o.espelho {
                    ox = l - 1 - ox;
                }
                destino[y * largura as usize + x] = origem[oy * l + ox];
            }
        }
        Self {
            largura,
            altura,
            pixels,
            opaca: self.opaca,
        }
    }

    /// De RGBA comum, como os decodificadores em Rust entregam.
    pub(crate) fn de_rgba(largura: u32, altura: u32, mut pixels: Vec<u8>) -> Self {
        for p in pixels.as_chunks_mut::<4>().0 {
            let a = u32::from(p[3]);
            let m = |c: u8| ((u32::from(c) * a + 127) / 255) as u8;
            *p = [m(p[2]), m(p[1]), m(p[0]), p[3]];
        }
        Self::nova(largura, altura, pixels)
    }
}

/// Para cada ponto da saída, onde começa a área dele e quanto vale cada ponto da entrada.
fn pesos(de: u32, para: u32) -> Vec<(usize, Vec<f32>)> {
    let razao = f64::from(de) / f64::from(para);
    (0..para)
        .map(|i| {
            let (a, b) = (f64::from(i) * razao, (f64::from(i + 1) * razao).min(f64::from(de)));
            let primeiro = a.floor() as usize;
            let ultimo = (b.ceil() as usize).min(de as usize).max(primeiro + 1);
            let v = (primeiro..ultimo)
                .map(|p| ((b.min(p as f64 + 1.0) - a.max(p as f64)).max(0.0) / (b - a)) as f32)
                .collect();
            (primeiro, v)
        })
        .collect()
}

#[cfg(test)]
mod testes {
    use super::*;

    fn numerada(l: u32, a: u32) -> Imagem {
        let p = (0..l * a).flat_map(|i| [i as u8, 0, 0, 255]).collect();
        Imagem::nova(l, a, p)
    }

    fn azuis(i: &Imagem) -> Vec<u8> {
        i.pixels.iter().step_by(4).copied().collect()
    }

    #[test]
    fn orientacoes_do_exif() {
        // 0 1 2
        // 3 4 5
        let esperado: [&[u8]; 8] = [
            &[0, 1, 2, 3, 4, 5],
            &[2, 1, 0, 5, 4, 3],
            &[5, 4, 3, 2, 1, 0],
            &[3, 4, 5, 0, 1, 2],
            &[0, 3, 1, 4, 2, 5],
            &[3, 0, 4, 1, 5, 2],
            &[5, 2, 4, 1, 3, 0],
            &[2, 5, 1, 4, 0, 3],
        ];
        for (n, e) in (1..=8).zip(esperado) {
            let o = Orientacao::do_exif(n);
            assert_eq!(o.para_exif(), n);
            assert_eq!(azuis(&numerada(3, 2).orientar(o)), e, "orientação {n}");
        }
    }

    #[test]
    fn girar_e_espelhar_o_que_se_ve() {
        for n in 1..=8 {
            let o = Orientacao::do_exif(n);
            let vista = numerada(3, 2).orientar(o);
            let girada = vista.clone().orientar(Orientacao::do_exif(6));
            assert_eq!(numerada(3, 2).orientar(o.girar(1)), girada, "giro sobre {n}");
            let espelhada = vista.orientar(Orientacao::do_exif(2));
            assert_eq!(numerada(3, 2).orientar(o.espelhar()), espelhada, "espelho sobre {n}");
        }
    }

    #[test]
    fn pontos_vao_e_voltam() {
        let t = (300.0, 200.0);
        for n in 1..=8 {
            let o = Orientacao::do_exif(n);
            let p = o.ponto((10.0, 20.0), t);
            assert_eq!(o.ponto_no_arquivo(p, t), (10.0, 20.0), "orientação {n}");
        }
        assert_eq!(Orientacao::do_exif(6).ponto((0.0, 0.0), t), (200.0, 0.0));
    }

    #[test]
    fn reduzir_faz_a_media() {
        let i = Imagem::nova(2, 2, [[0, 0, 0, 255], [100; 4], [200; 4], [100, 0, 0, 255]].concat());
        assert_eq!(i.reduzir(1, 1).pixels[0], 100);
        let u = Imagem::nova(301, 77, vec![130; 301 * 77 * 4]);
        assert!(u.reduzir(40, 11).pixels.iter().all(|&p| p == 130));
    }

    #[test]
    fn pedidos_medidos() {
        let em_pe = Orientacao::do_exif(6);
        let (t, _) = Pedido::Caber(Some((1000, 1000))).medir((4000, 3000), em_pe);
        assert_eq!(t, (1000, 750));
        let (t, _) = Pedido::Caber(Some((300, 1000))).medir((4000, 3000), em_pe);
        assert_eq!(t, (400, 300));
        let (t, _) = Pedido::Caber(Some((9000, 9000))).medir((40, 30), em_pe);
        assert_eq!(t, (40, 30));
        let r = Regiao {
            x: 3990,
            y: 0,
            largura: 10,
            altura: 3000,
        };
        let (t, r) = Pedido::Pedaco(r, 0.5).medir((4000, 3000), Orientacao::default());
        assert_eq!((t, r.x, r.largura, r.altura), ((2000, 1500), 1995, 5, 1500));
    }
}
