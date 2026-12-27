//! Zoom e posição da foto na janela. Só contas: nada aqui conhece a tela.
//!
//! As medidas são em pixels da tela; as da foto, em pontos dela já em pé e no tamanho natural.

/// Quantos pixels da tela um ponto da foto pode ocupar.
const MAXIMO: f64 = 32.0;
/// O menor zoom de uma foto que caberia maior na janela.
const MINIMO: f64 = 0.1;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Vista {
    /// Tamanho da foto em pé.
    pub foto: (f64, f64),
    pub janela: (f64, f64),
    /// Pixels da tela por ponto da foto.
    pub zoom: f64,
    /// O ponto da foto no meio da janela.
    pub centro: (f64, f64),
    /// O que muda de uma situação para outra.
    pub regra: Regra,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Regra {
    /// A foto menor que a janela cresce até enchê-la, como os desenhos.
    pub aumenta: bool,
    /// Pode ficar menor do que a janela pede, até `MINIMO`.
    pub encolhe: bool,
    /// Espaço livre em volta da foto inteira, em pixels.
    pub folga: f64,
}

impl Vista {
    pub fn nova(foto: (u32, u32), janela: (u32, u32), regra: Regra) -> Self {
        let mut v = Self {
            foto: (f64::from(foto.0), f64::from(foto.1)),
            janela: (f64::from(janela.0.max(1)), f64::from(janela.1.max(1))),
            zoom: 1.0,
            centro: (0.0, 0.0),
            regra,
        };
        v.ajustar();
        v
    }

    /// O zoom em que a foto inteira cabe na janela. Foto pequena fica no tamanho dela.
    pub fn zoom_ajustado(&self) -> f64 {
        let livre = |n: f64| (n - self.regra.folga * 2.0).max(1.0);
        let z = (livre(self.janela.0) / self.foto.0).min(livre(self.janela.1) / self.foto.1);
        if self.regra.aumenta { z } else { z.min(1.0) }
    }

    pub fn zoom_minimo(&self) -> f64 {
        let z = self.zoom_ajustado();
        if self.regra.encolhe { z.min(MINIMO) } else { z }
    }

    pub fn regrar(&mut self, regra: Regra) {
        let ajustada = self.ajustada();
        self.regra = regra;
        if ajustada {
            self.ajustar();
        } else {
            self.ampliar(self.zoom, None);
        }
    }

    pub fn ajustada(&self) -> bool {
        (self.zoom / self.zoom_ajustado() - 1.0).abs() < 1e-6
    }

    pub fn ajustar(&mut self) {
        self.zoom = self.zoom_ajustado();
        self.centro = (self.foto.0 / 2.0, self.foto.1 / 2.0);
    }

    /// Muda o tamanho da janela; quem via a foto inteira continua vendo.
    pub fn redimensionar(&mut self, janela: (u32, u32)) {
        let ajustada = self.ajustada();
        self.janela = (f64::from(janela.0.max(1)), f64::from(janela.1.max(1)));
        if ajustada {
            self.ajustar();
        } else {
            self.ampliar(self.zoom, None);
        }
    }

    /// Vai para este zoom sem mover o que está em `ponto` da janela, ou no meio dela.
    pub fn ampliar(&mut self, zoom: f64, ponto: Option<(f64, f64)>) {
        let minimo = self.zoom_minimo();
        let zoom = zoom.clamp(minimo, MAXIMO.max(minimo));
        let p = ponto.unwrap_or((self.janela.0 / 2.0, self.janela.1 / 2.0));
        let (dx, dy) = (p.0 - self.janela.0 / 2.0, p.1 - self.janela.1 / 2.0);
        self.centro.0 += dx / self.zoom - dx / zoom;
        self.centro.1 += dy / self.zoom - dy / zoom;
        self.zoom = zoom;
        self.prender();
    }

    /// A foto acompanha o ponteiro.
    pub fn arrastar(&mut self, dx: f64, dy: f64) {
        self.centro.0 -= dx / self.zoom;
        self.centro.1 -= dy / self.zoom;
        self.prender();
    }

    /// Nunca mostra sobra de um lado enquanto falta foto do outro.
    fn prender(&mut self) {
        let eixo = |centro: f64, foto: f64, janela: f64| {
            let meia = janela / self.zoom / 2.0 - self.regra.folga / self.zoom;
            if meia * 2.0 >= foto {
                foto / 2.0
            } else {
                centro.clamp(meia, foto - meia)
            }
        };
        self.centro = (
            eixo(self.centro.0, self.foto.0, self.janela.0),
            eixo(self.centro.1, self.foto.1, self.janela.1),
        );
    }

    /// Canto da foto na janela.
    pub fn origem(&self) -> (f64, f64) {
        (
            self.janela.0 / 2.0 - self.centro.0 * self.zoom,
            self.janela.1 / 2.0 - self.centro.1 * self.zoom,
        )
    }

    pub fn na_foto(&self, (x, y): (f64, f64)) -> (f64, f64) {
        let o = self.origem();
        ((x - o.0) / self.zoom, (y - o.1) / self.zoom)
    }

    /// O pedaço da foto à vista, com uma folga em volta, em frações da janela.
    pub fn a_vista(&self, folga: f64) -> (f64, f64, f64, f64) {
        let (fx, fy) = (self.janela.0 * folga, self.janela.1 * folga);
        let a = self.na_foto((-fx, -fy));
        let b = self.na_foto((self.janela.0 + fx, self.janela.1 + fy));
        (a.0.max(0.0), a.1.max(0.0), b.0.min(self.foto.0), b.1.min(self.foto.1))
    }

    /// Um passo da animação até `alvo`; `t` vai de 0 a 1.
    pub fn a_caminho(&self, alvo: &Self, t: f64) -> Self {
        // O zoom muda em proporção, para a velocidade parecer a mesma do começo ao fim.
        let zoom = self.zoom * (alvo.zoom / self.zoom).powf(t);
        // O canto anda junto com o zoom, e o ponto sob o mouse fica parado.
        let q = if (alvo.zoom - self.zoom).abs() < 1e-9 {
            t
        } else {
            (zoom - self.zoom) / (alvo.zoom - self.zoom)
        };
        let (a, b) = (self.origem(), alvo.origem());
        let o = (a.0 + (b.0 - a.0) * q, a.1 + (b.1 - a.1) * q);
        Self {
            zoom,
            centro: ((alvo.janela.0 / 2.0 - o.0) / zoom, (alvo.janela.1 / 2.0 - o.1) / zoom),
            ..*alvo
        }
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    const N: Regra = Regra {
        aumenta: false,
        encolhe: false,
        folga: 0.0,
    };

    fn perto(a: (f64, f64), b: (f64, f64)) -> bool {
        (a.0 - b.0).abs() < 1e-6 && (a.1 - b.1).abs() < 1e-6
    }

    #[test]
    fn abre_inteira_e_centralizada() {
        let v = Vista::nova((4000, 3000), (1000, 1000), N);
        assert_eq!(v.zoom, 0.25);
        assert!(v.ajustada() && perto(v.origem(), (0.0, 125.0)));
        let v = Vista::nova((100, 50), (1000, 1000), N);
        assert_eq!((v.zoom, v.origem()), (1.0, (450.0, 475.0)));
        assert_eq!(
            Vista::nova((100, 50), (1000, 1000), Regra { aumenta: true, ..N }).zoom,
            10.0
        );
    }

    #[test]
    fn zoom_segura_o_ponto_do_mouse() {
        let mut v = Vista::nova((4000, 3000), (1000, 750), N);
        let p = (300.0, 400.0);
        let antes = v.na_foto(p);
        v.ampliar(0.8, Some(p));
        assert!(perto(v.na_foto(p), antes));
        let de = v;
        v.ampliar(2.0, Some(p));
        for t in [0.0, 0.3, 0.7, 1.0] {
            assert!(perto(de.a_caminho(&v, t).na_foto(p), antes), "em {t}");
        }
        v.ampliar(0.0001, Some(p));
        assert!(v.ajustada() && perto(v.centro, (2000.0, 1500.0)));
        v.ampliar(1e9, None);
        assert_eq!(v.zoom, 32.0);
    }

    #[test]
    fn arrastar_para_na_borda() {
        let mut v = Vista::nova((4000, 3000), (1000, 750), N);
        v.arrastar(500.0, 500.0);
        assert!(perto(v.origem(), (0.0, 0.0)));
        v.ampliar(1.0, None);
        v.arrastar(1e6, -1e6);
        assert!(perto(v.origem(), (0.0, -2250.0)));
        assert_eq!(v.a_vista(0.0), (0.0, 2250.0, 1000.0, 3000.0));
    }

    #[test]
    fn janela_muda_de_tamanho() {
        let mut v = Vista::nova((4000, 3000), (1000, 750), N);
        v.redimensionar((2000, 1500));
        assert!(v.ajustada() && v.zoom == 0.5);
        v.ampliar(1.0, None);
        v.redimensionar((800, 600));
        assert_eq!(v.zoom, 1.0);
    }

    #[test]
    fn folga_e_zoom_menor_que_a_janela() {
        let mut v = Vista::nova((1000, 1000), (1000, 1000), Regra { folga: 50.0, ..N });
        assert!(v.zoom == 0.9 && perto(v.origem(), (50.0, 50.0)));
        v.ampliar(2.0, None);
        v.arrastar(1e6, 0.0);
        assert!(perto(v.origem(), (50.0, -500.0)));
        v.ajustar();
        v.regrar(Regra { encolhe: true, ..N });
        assert_eq!(v.zoom, 1.0);
        v.ampliar(0.0, Some((0.0, 0.0)));
        assert!(v.zoom == 0.1 && !v.ajustada() && perto(v.origem(), (450.0, 450.0)));
    }
}
