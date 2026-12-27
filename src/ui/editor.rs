//! A edição, no desenho do Fotos: recortar, aprimorar, estilizar e escrever à mão.
//!
//! A prévia é feita só no tamanho da tela, uma de cada vez: se um controle anda enquanto uma está sendo feita,
//! a próxima já nasce com o valor mais novo.

use super::tema::*;
use super::visualizador::{Aberto, Gravada, barra, medidas, rodape_do_zoom};
use super::{Acao, Enviar, Janela, Message, Pergunta, ao};
use crate::sistema;
use nucleo::decod::{self, Imagem};
use nucleo::desenho::{self, Traco};
use nucleo::edicao::{self, Ajustes, Destino, Edicao, FILTROS};
use nucleo::miniaturas::{self, Bytes};
use nucleo::recorte::Quadro;
use nucleo::tela::Moldura;
use nucleo::visor::proteger;
use std::path::PathBuf;
use std::sync::Arc;
use windows_reactor::*;

/// Mudanças que podem ser desfeitas.
const PASSOS: usize = 60;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Aba {
    Recortar,
    Aprimorar,
    Estilizar,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ferramenta {
    Caneta,
    Marca,
    Borracha,
}

/// Como a caneta e o marca-texto ficaram da última vez.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Ponta {
    /// Em `TINTAS`.
    cor: usize,
    /// De 1 a 30, em milésimos do maior lado da foto.
    largura: f64,
    /// Em `ESTILOS`.
    estilo: usize,
}

pub const PONTAS: [Ponta; 2] = [
    Ponta {
        cor: 7,
        largura: 5.0,
        estilo: 0,
    },
    Ponta {
        cor: 11,
        largura: 9.0,
        estilo: 0,
    },
];

/// O que se escreve sobre a foto. Antes de concluir, nada disto conta como edição.
#[derive(Clone, Debug, PartialEq)]
pub struct Tinta {
    pub ferramenta: Ferramenta,
    /// O traço sendo feito agora.
    pub atual: Option<Traco>,
    antes: Edicao,
}

/// As cores do Fotos, em cinco linhas de seis.
const TINTAS: [(&str, Color); 30] = [
    ("Preto", Color::rgb(0x00, 0x00, 0x00)),
    ("Branco", Color::rgb(0xff, 0xff, 0xff)),
    ("Cinza-claro", Color::rgb(0xd1, 0xd3, 0xd4)),
    ("Cinza", Color::rgb(0xa7, 0xa9, 0xac)),
    ("Cinza médio", Color::rgb(0x80, 0x82, 0x85)),
    ("Cinza-escuro", Color::rgb(0x58, 0x59, 0x5b)),
    ("Magenta", Color::rgb(0xb3, 0x15, 0x64)),
    ("Vermelho", Color::rgb(0xe6, 0x1b, 0x1b)),
    ("Laranja", Color::rgb(0xff, 0x84, 0x13)),
    ("Laranja-claro", Color::rgb(0xff, 0xaa, 0x00)),
    ("Ouro", Color::rgb(0xff, 0xce, 0x00)),
    ("Amarelo", Color::rgb(0xff, 0xe6, 0x00)),
    ("Limão", Color::rgb(0xa2, 0xe6, 0x1b)),
    ("Verde", Color::rgb(0x26, 0xe6, 0x00)),
    ("Verde-escuro", Color::rgb(0x00, 0x80, 0x55)),
    ("Ciano", Color::rgb(0x00, 0xaa, 0xcc)),
    ("Azul", Color::rgb(0x00, 0x4d, 0xe6)),
    ("Anil", Color::rgb(0x66, 0x00, 0xcc)),
    ("Roxo", Color::rgb(0x80, 0x00, 0xcc)),
    ("Roxo-escuro", Color::rgb(0x60, 0x00, 0x80)),
    ("Pele", Color::rgb(0xf7, 0xd7, 0xc4)),
    ("Bege", Color::rgb(0xbb, 0x91, 0x67)),
    ("Marrom", Color::rgb(0x8e, 0x56, 0x2e)),
    ("Marrom-escuro", Color::rgb(0x61, 0x3d, 0x30)),
    ("Rosa", Color::rgb(0xfc, 0x99, 0xfc)),
    ("Pêssego", Color::rgb(0xff, 0xc6, 0x80)),
    ("Amarelo-claro", Color::rgb(0xff, 0xff, 0x80)),
    ("Verde-água", Color::rgb(0x17, 0xce, 0xa2)),
    ("Azul-claro", Color::rgb(0x80, 0xd6, 0xff)),
    ("Lilás", Color::rgb(0xbc, 0xb3, 0xff)),
];

/// Nome, desenho, se é uma linha reta e as setas do começo e do fim.
type Estilo = (&'static str, &'static str, bool, [bool; 2]);

const ESTILOS: [Estilo; 6] = [
    ("À mão livre", glifo::LIVRE, false, [false, false]),
    ("À mão livre com seta", glifo::LIVRE_SETA, false, [false, true]),
    ("À mão livre com seta dupla", glifo::LIVRE_DUPLA, false, [true, true]),
    ("Linha", glifo::RETA, true, [false, false]),
    ("Seta", glifo::SETA, true, [false, true]),
    ("Seta dupla", glifo::SETA_DUPLA, true, [true, true]),
];

/// Nome e largura sobre altura. Zero é livre, e menos um, a da própria foto.
const PROPORCOES: [(&str, f64); 15] = [
    ("Forma livre", 0.0),
    ("Original", -1.0),
    ("Quadrado", 1.0),
    ("9 : 16", 9.0 / 16.0),
    ("16 : 9", 16.0 / 9.0),
    ("4 : 5", 4.0 / 5.0),
    ("5 : 4", 5.0 / 4.0),
    ("3 : 4", 3.0 / 4.0),
    ("4 : 3", 4.0 / 3.0),
    ("2 : 3", 2.0 / 3.0),
    ("3 : 2", 3.0 / 2.0),
    ("5 : 7", 5.0 / 7.0),
    ("7 : 5", 7.0 / 5.0),
    ("1 : 2", 1.0 / 2.0),
    ("2 : 1", 2.0),
];

/// Nome, desenho, como ler e como mudar.
type Controle = (&'static str, &'static str, fn(&Ajustes) -> f32, fn(&mut Ajustes, f32));

/// Os seis primeiros são da luz; os outros, da cor.
const CONTROLES: [Controle; 10] = [
    ("Brilho", glifo::LUZ, |a| a.brilho, |a, v| a.brilho = v),
    ("Exposição", glifo::EXPOSICAO, |a| a.exposicao, |a, v| a.exposicao = v),
    ("Contraste", glifo::CONTRASTE, |a| a.contraste, |a, v| a.contraste = v),
    ("Destaques", glifo::DESTAQUES, |a| a.realces, |a, v| a.realces = v),
    ("Sombras", glifo::SOMBRAS, |a| a.sombras, |a, v| a.sombras = v),
    ("Vinheta", glifo::VINHETA, |a| a.vinheta, |a, v| a.vinheta = v),
    ("Saturação", glifo::CONTA_GOTAS, |a| a.saturacao, |a, v| a.saturacao = v),
    ("Calor", glifo::TERMOMETRO, |a| a.calor, |a, v| a.calor = v),
    ("Tonalidade", glifo::GOTA, |a| a.matiz, |a, v| a.matiz = v),
    ("Nitidez", glifo::NITIDEZ, |a| a.nitidez, |a, v| a.nitidez = v),
];
const DA_LUZ: usize = 6;
/// Número do controle de endireitar, para juntar os passos dele ao desfazer.
const ANGULO: usize = CONTROLES.len();

pub struct Editor {
    id: u64,
    /// Como está no arquivo, no tamanho da tela. Nada enquanto é lida.
    base: Option<Arc<Imagem>>,
    amostras: Vec<Bytes>,
    edicao: Edicao,
    passado: Vec<Edicao>,
    futuro: Vec<Edicao>,
    /// Arrastar um controle conta como uma mudança só.
    arrastando: Option<usize>,
    aba: Aba,
    /// Os grupos: claro, cor e filtros.
    abertos: [bool; 3],
    todos_os_filtros: bool,
    proporcao: usize,
    comparando: bool,
    pub tinta: Option<Tinta>,
    ocupada: bool,
    pendente: bool,
    gravando: bool,
}

impl Editor {
    pub fn recortando(&self) -> bool {
        self.aba == Aba::Recortar && self.tinta.is_none() && !self.comparando
    }

    /// Guarda o estado de agora, antes de uma mudança.
    fn marcar(&mut self, controle: Option<usize>) {
        if controle.is_some() && self.arrastando == controle {
            return;
        }
        self.arrastando = controle;
        self.futuro.clear();
        self.passado.push(self.edicao.clone());
        if self.passado.len() > PASSOS {
            self.passado.remove(0);
        }
    }
}

impl Janela {
    fn comecar_edicao(&mut self, context: &ComponentContext<Self>) {
        let Some(a) = &mut self.aberto else { return };
        let Some(f) = a.ficha else { return };
        a.visor.parar_animacao();
        let tela = a.visor.tela();
        tela.editar(true);
        let caixa = tela.tamanho();
        // Um giro que o formato não guarda ainda está só na tela: entra na edição.
        let mut e = Edicao::default();
        if !nucleo::giro::guarda(f.tipo) {
            e.orientacao = e.orientacao.girar((4 + a.orientacao.giros - f.orientacao.giros) % 4);
        }
        self.editor = Some(Editor {
            id: a.id,
            base: None,
            amostras: Vec::new(),
            edicao: e,
            passado: Vec::new(),
            futuro: Vec::new(),
            arrastando: None,
            aba: Aba::Recortar,
            abertos: [false, false, true],
            todos_os_filtros: false,
            proporcao: 0,
            comparando: false,
            tinta: None,
            ocupada: false,
            pendente: false,
            gravando: false,
        });
        let (id, p, c) = (a.id, a.caminho(), context.completion());
        self.regrar();
        std::thread::spawn(move || {
            let r = proteger(|| decod::abrir(&p, Some(caixa))).ok().map(|a| {
                let pequena = proteger(|| decod::abrir(&p, Some((144, 144))));
                let pequena = pequena.map(|p| p.imagem.orientar(p.orientacao));
                let amostras = pequena.into_iter().flat_map(|i| {
                    FILTROS.iter().filter_map(move |f| {
                        let mut i = i.clone();
                        f.1.aplicar(&mut i, None);
                        miniaturas::codificar(&i)
                    })
                });
                (Arc::new(a.imagem), amostras.collect())
            });
            _ = c.complete(Message::Editavel(id, r));
        });
    }

    pub(super) fn editavel(&mut self, id: u64, r: Option<(Arc<Imagem>, Vec<Bytes>)>, context: &ComponentContext<Self>) {
        let Some(ed) = self.editor.as_mut().filter(|e| e.id == id) else {
            return;
        };
        let Some((base, amostras)) = r else {
            self.sair_da_edicao();
            self.avisar(InfoBarSeverity::Error, "Esta foto não pôde ser aberta para edição.");
            return;
        };
        (ed.base, ed.amostras) = (Some(base), amostras);
        self.por_recorte();
        self.pedir_previa(context);
    }

    pub(super) fn sair_da_edicao(&mut self) {
        let Some(ed) = self.editor.take() else { return };
        let Some(a) = &mut self.aberto else { return };
        a.toque.recorte.replace(None);
        a.toque.riscando.set(None);
        let tela = a.visor.tela();
        tela.recorte(None, Moldura::Nenhuma);
        if let (true, Some(f)) = (ed.id == a.id, a.ficha) {
            if !nucleo::giro::guarda(f.tipo) {
                a.orientacao = f.orientacao;
            }
            if let Some(b) = ed.base {
                tela.por_base(a.id, b, f.natural, a.orientacao);
            }
        }
        tela.editar(false);
        self.regrar();
        self.focar();
    }

    /// Tamanho da foto em pé, com o giro da edição.
    fn em_pe(&self) -> Option<(f64, f64)> {
        let (a, ed) = (self.aberto.as_ref()?, self.editor.as_ref()?);
        let f = a.ficha?;
        let (l, h) = f.orientacao_gravada(a).depois(ed.edicao.orientacao).tamanho(f.natural);
        Some((f64::from(l), f64::from(h)))
    }

    /// Mostra o quadro na tela e o entrega ao mouse, só na aba de recorte.
    fn por_recorte(&self) {
        self.regrar();
        let (Some(a), Some(ed), Some(foto)) = (&self.aberto, &self.editor, self.em_pe()) else {
            return;
        };
        let q = ed.edicao.recorte.filter(|_| !ed.comparando);
        if ed.recortando() && ed.base.is_some() {
            let q = q.unwrap_or(Quadro::inteiro(foto));
            let p = match PROPORCOES[ed.proporcao].1 {
                p if p < 0.0 => Some(foto.0 / foto.1),
                p => (p > 0.0).then_some(p),
            };
            a.toque.recorte.replace(Some((q, p, foto)));
            a.visor.recorte(Some(q), Moldura::Alcas);
        } else {
            a.toque.recorte.replace(None);
            a.visor.recorte(q, Moldura::Nenhuma);
        }
        a.toque.riscando.set(ed.tinta.as_ref().map(|_| false));
    }

    pub(super) fn recortou(&mut self, context: &ComponentContext<Self>) {
        let Some(foto) = self.em_pe() else { return };
        let (Some(a), Some(ed)) = (&self.aberto, &mut self.editor) else {
            return;
        };
        let Some(q) = a.toque.recorte.borrow().map(|r| r.0) else {
            return;
        };
        a.visor.recorte(Some(q), Moldura::Alcas);
        let q = (q != Quadro::inteiro(foto)).then_some(q);
        if q != ed.edicao.recorte {
            ed.marcar(None);
            ed.edicao.recorte = q;
            // A vinheta acompanha o recorte.
            if ed.edicao.ajustes.vinheta != 0.0 {
                self.pedir_previa(context);
            }
        }
    }

    /// O mouse anda com a caneta apertada, ou acabou de soltá-la.
    pub(super) fn riscou(&mut self, ponto: Option<(f64, f64)>, context: &ComponentContext<Self>) {
        let Some(foto) = self.em_pe() else { return };
        let Some(ed) = &mut self.editor else { return };
        let Some(t) = &mut ed.tinta else { return };
        match (ponto, t.ferramenta) {
            (Some(p), Ferramenta::Borracha) => {
                let alcance = foto.0.max(foto.1) * 0.006;
                let Some(i) = desenho::no_ponto(&ed.edicao.tracos, p, alcance) else {
                    return;
                };
                ed.marcar(None);
                ed.edicao.tracos.remove(i);
            }
            (Some(p), f) => {
                let marca = f == Ferramenta::Marca;
                let ponta = self.pontas[usize::from(marca)];
                let largura = foto.0.max(foto.1) * ponta.largura / 1000.0 * if marca { 3.0 } else { 1.0 };
                let (_, _, reta, pontas) = ESTILOS[ponta.estilo];
                let cor = TINTAS[ponta.cor].1;
                let traco = t.atual.get_or_insert_with(|| Traco {
                    pontos: Vec::new(),
                    cor: [cor.r, cor.g, cor.b],
                    largura,
                    marca,
                    pontas,
                });
                if reta {
                    traco.pontos.truncate(1);
                }
                traco.pontos.push(p);
            }
            (None, _) => {
                let Some(novo) = t.atual.take() else { return };
                ed.marcar(None);
                ed.edicao.tracos.push(novo);
            }
        }
        self.pedir_previa(context);
    }

    fn pedir_previa(&mut self, context: &ComponentContext<Self>) {
        let foto = self.em_pe();
        let (Some(a), Some(ed), Some(foto)) = (&self.aberto, &mut self.editor, foto) else {
            return;
        };
        let (Some(base), Some(f)) = (&ed.base, a.ficha) else {
            return;
        };
        if ed.ocupada {
            ed.pendente = true;
            return;
        }
        ed.ocupada = true;
        let mut e = if ed.comparando {
            // A original, no mesmo giro, para os olhos compararem o mesmo lugar.
            Edicao {
                orientacao: ed.edicao.orientacao,
                ..Default::default()
            }
        } else {
            ed.edicao.clone()
        };
        e.tracos.extend(ed.tinta.as_ref().and_then(|t| t.atual.clone()));
        let (base, o, id, c) = (Arc::clone(base), f.orientacao_gravada(a), ed.id, context.completion());
        let em_pe = (foto.0 as u32, foto.1 as u32);
        std::thread::spawn(move || {
            let i = Arc::new(e.previa(&base, f.natural, o));
            _ = c.complete(Message::Previa(id, i, em_pe));
        });
    }

    pub(super) fn chegou_previa(
        &mut self,
        id: u64,
        i: Arc<Imagem>,
        natural: (u32, u32),
        context: &ComponentContext<Self>,
    ) {
        let (Some(a), Some(ed)) = (&self.aberto, &mut self.editor) else {
            return;
        };
        if ed.id != id {
            return;
        }
        a.visor.tela().por_base(id, i, natural, decod::Orientacao::default());
        ed.ocupada = false;
        if std::mem::take(&mut ed.pendente) {
            self.pedir_previa(context);
        }
    }

    pub(super) fn agir_na_edicao(&mut self, acao: Acao, context: &ComponentContext<Self>) {
        if acao == Acao::Editar {
            if self.editor.is_none() {
                self.comecar_edicao(context);
            }
            return;
        }
        let Some(foto) = self.em_pe() else { return };
        let Some(ed) = &mut self.editor else { return };
        if ed.gravando || ed.base.is_none() {
            return;
        }
        match acao {
            Acao::Aba(aba) => ed.aba = aba,
            Acao::Abrir(i, sim) => {
                ed.abertos[i] = sim;
                return;
            }
            Acao::MaisFiltros => {
                ed.todos_os_filtros = !ed.todos_os_filtros;
                return;
            }
            Acao::Filtro(i) => {
                ed.marcar(None);
                ed.edicao.filtro = i;
            }
            Acao::Ajuste(i, v) => {
                // O controle também avisa quando é o app que o move.
                if CONTROLES[i].2(&ed.edicao.ajustes) == v {
                    return;
                }
                ed.marcar(Some(i));
                CONTROLES[i].3(&mut ed.edicao.ajustes, v);
            }
            Acao::Endireitar(v) => {
                if ed.edicao.angulo == v {
                    return;
                }
                ed.marcar(Some(ANGULO));
                ed.edicao.angulo = v;
            }
            Acao::Virar { giros, espelhar } => {
                ed.marcar(None);
                let mut foto = foto;
                for _ in 0..giros {
                    ed.edicao.girar(foto);
                    foto = (foto.1, foto.0);
                }
                if espelhar {
                    ed.edicao.espelhar(foto);
                }
                if giros % 2 == 1 {
                    // Uma proporção presa deixaria de valer com o quadro deitado.
                    ed.proporcao = 0;
                }
            }
            Acao::Proporcao(i) => {
                ed.proporcao = i;
                let p = match PROPORCOES[i].1 {
                    p if p < 0.0 => foto.0 / foto.1,
                    p => p,
                };
                if p > 0.0 {
                    let q = Quadro::inteiro(foto).com_proporcao(p);
                    ed.marcar(None);
                    ed.edicao.recorte = (q != Quadro::inteiro(foto)).then_some(q);
                }
            }
            Acao::Comparar => ed.comparando = !ed.comparando,
            Acao::Reverter => {
                ed.marcar(None);
                ed.edicao = Edicao::default();
                ed.proporcao = 0;
            }
            Acao::Desfazer => {
                let Some(e) = ed.passado.pop() else { return };
                ed.futuro.push(std::mem::replace(&mut ed.edicao, e));
                ed.arrastando = None;
            }
            Acao::Refazer => {
                let Some(e) = ed.futuro.pop() else { return };
                ed.passado.push(std::mem::replace(&mut ed.edicao, e));
                ed.arrastando = None;
            }
            Acao::Escrever => {
                ed.comparando = false;
                ed.tinta = Some(Tinta {
                    ferramenta: Ferramenta::Caneta,
                    atual: None,
                    antes: ed.edicao.clone(),
                });
            }
            Acao::Ferramenta(f) => {
                if let Some(t) = &mut ed.tinta {
                    t.ferramenta = f;
                }
                return;
            }
            Acao::CorDaTinta(_) | Acao::LarguraDaTinta(_) | Acao::EstiloDaTinta(_) => {
                if let Some(t) = &ed.tinta {
                    let p = &mut self.pontas[usize::from(t.ferramenta == Ferramenta::Marca)];
                    match acao {
                        Acao::CorDaTinta(i) => p.cor = i,
                        Acao::LarguraDaTinta(v) => p.largura = v,
                        Acao::EstiloDaTinta(i) => p.estilo = i,
                        _ => {}
                    }
                }
                return;
            }
            Acao::FecharTinta(fica) => {
                if let Some(t) = ed.tinta.take()
                    && !fica
                {
                    ed.edicao = t.antes;
                }
            }
            Acao::CopiarImagem => return self.copiar_imagem(context),
            Acao::Gravar(Destino::Original) => {
                self.pergunta = Some(Pergunta::Substituir);
                return;
            }
            Acao::Gravar(d) => return self.gravar(d, context),
            _ => return,
        }
        self.por_recorte();
        self.pedir_previa(context);
    }

    /// Escape na edição: primeiro sai da tinta, depois da edição.
    pub(super) fn voltar_da_edicao(&mut self, context: &ComponentContext<Self>) {
        if self.editor.as_ref().is_some_and(|e| e.tinta.is_some()) {
            self.agir_na_edicao(Acao::FecharTinta(false), context);
        } else if self.editor.as_ref().is_some_and(|e| e.gravando) {
            // Sair agora esconderia o resultado da gravação.
        } else if self
            .editor
            .as_ref()
            .is_some_and(|e| !e.edicao.vazia() && !e.passado.is_empty())
        {
            self.pergunta = Some(Pergunta::Descartar);
        } else {
            self.sair_da_edicao();
        }
    }

    pub(super) fn gravar(&mut self, d: Destino, context: &ComponentContext<Self>) {
        let (Some(a), Some(ed)) = (&self.aberto, &mut self.editor) else {
            return;
        };
        if ed.gravando {
            return;
        }
        ed.gravando = true;
        let (p, e, c) = (a.caminho(), ed.edicao.clone(), context.completion());
        std::thread::spawn(move || {
            let r = edicao::gravar(&p, &e, d);
            _ = c.complete(Message::Gravou(p, d, r));
        });
    }

    fn copiar_imagem(&mut self, context: &ComponentContext<Self>) {
        let (Some(a), Some(ed)) = (&self.aberto, &self.editor) else {
            return;
        };
        let (p, e, c, janela) = (a.caminho(), ed.edicao.clone(), context.completion(), self.janela);
        std::thread::spawn(move || {
            let r = proteger(|| decod::abrir(&p, None));
            let foi = r.is_ok_and(|a| sistema::copiar_imagem(janela, &e.aplicar(a.imagem.orientar(a.orientacao))));
            _ = c.complete(if foi {
                Message::Avisar(InfoBarSeverity::Success, "Imagem copiada.".into())
            } else {
                Message::Avisar(
                    InfoBarSeverity::Error,
                    "A imagem não foi copiada. Tente de novo.".into(),
                )
            });
        });
    }

    pub(super) fn gravou(
        &mut self,
        p: PathBuf,
        d: Destino,
        r: Result<PathBuf, String>,
        context: &ComponentContext<Self>,
    ) {
        if let Some(ed) = &mut self.editor {
            ed.gravando = false;
        }
        match r {
            Ok(novo) => {
                // A foto pode ter sido trocada ou fechada enquanto a cópia era gravada.
                if self.aberto.as_ref().is_some_and(|a| a.caminho() == p) {
                    self.sair_da_edicao();
                    if d == Destino::Copia {
                        self.mostrar_copia(&novo, context);
                    } else {
                        self.mostrar_atual(1, context);
                    }
                }
                let nome = novo.file_name().unwrap_or_default().to_string_lossy();
                self.avisar(InfoBarSeverity::Success, format!("Salva como {nome}."));
            }
            Err(e) => self.avisar(InfoBarSeverity::Error, format!("A foto não foi salva: {e}.")),
        }
    }

    /// À esquerda da barra de título.
    pub(super) fn barra_da_edicao(&self, ed: &Editor, e: &Enviar, c: &Cores) -> Vec<KeyedView> {
        let b = |chave: &'static str, g: &str, nome: &str, pode: bool, a: Acao| {
            keyed(
                chave,
                botao_cru(g, nome)
                    .is_enabled(pode && !ed.gravando)
                    .on_click(ao(e, a))
                    .tooltip(nome),
            )
        };
        let reverter = Thickness::new(0.0, 0.0, -2.0, 0.0);
        let normal = Thickness::new(4.0, 0.0, 4.0, 0.0);
        let escrito = |chave: &'static str, margem: Thickness, estilo: ButtonStyle, nome: &str, pode: bool, a: Acao| {
            keyed(
                chave,
                Button::new()
                    .style(estilo)
                    .height(32.0)
                    .margin(margem)
                    .vertical_alignment(VerticalAlignment::Center)
                    .is_enabled(pode && !ed.gravando)
                    .on_click(ao(e, a))
                    .content(nome),
            )
        };
        let desfazer = b(
            "desfazer",
            glifo::DESFAZER,
            "Desfazer (Ctrl+Z)",
            !ed.passado.is_empty(),
            Acao::Desfazer,
        );
        let refazer = b(
            "refazer",
            glifo::REFAZER,
            "Refazer (Ctrl+Y)",
            !ed.futuro.is_empty(),
            Acao::Refazer,
        );
        let linha = keyed("linha", divisoria(c, 24.0).margin(Thickness::new(5.0, 0.0, 4.0, 0.0)));
        if ed.tinta.is_some() {
            return vec![
                desfazer,
                refazer,
                linha,
                escrito(
                    "cancelar",
                    normal,
                    ButtonStyle::Subtle,
                    "Cancelar",
                    true,
                    Acao::FecharTinta(false),
                ),
                escrito(
                    "concluir",
                    normal,
                    ButtonStyle::Default,
                    "Concluído",
                    true,
                    Acao::FecharTinta(true),
                ),
            ];
        }
        let mudou = !ed.edicao.vazia();
        let nome = if ed.comparando {
            "Voltar à edição"
        } else {
            "Comparar com a original"
        };
        vec![
            b(
                "comparar",
                glifo::COMPARAR,
                nome,
                mudou || ed.comparando,
                Acao::Comparar,
            ),
            escrito(
                "reverter",
                reverter,
                ButtonStyle::Subtle,
                "Reverter",
                mudou,
                Acao::Reverter,
            ),
            desfazer,
            refazer,
            linha,
            b("tinta", glifo::CANETA, "Desenhar", ed.base.is_some(), Acao::Escrever),
        ]
    }

    /// As canetas, no meio da barra de título. A escolhida abre as cores, a espessura e o estilo dela.
    pub(super) fn estojo(&self, t: &Tinta, e: &Enviar) -> Grid {
        let v = [Ferramenta::Caneta, Ferramenta::Marca, Ferramenta::Borracha].map(|f| {
            let corpo = if self.esquema == ColorScheme::Light {
                Color::rgb(0x40, 0x40, 0x40)
            } else {
                BRANCO
            };
            let (nome, figura): (_, View) = match f {
                Ferramenta::Caneta => {
                    let cor = TINTAS[self.pontas[0].cor].1;
                    let partes = [(glifo::CANETA_COR, cor), (glifo::CANETA_CORPO, corpo)];
                    (
                        "Caneta",
                        colorido(&partes, (16.0, 16.0), if t.ferramenta == f { 0.875 } else { 1.0 })
                            .margin(Thickness::new(0.0, 0.0, 0.0, if t.ferramenta == f { 4.0 } else { 0.0 }))
                            .into(),
                    )
                }
                Ferramenta::Marca => {
                    let cor = TINTAS[self.pontas[1].cor].1;
                    let partes = [(glifo::MARCA_COR, cor), (glifo::MARCA_CORPO, corpo)];
                    (
                        "Marca-texto",
                        colorido(&partes, (16.0, 16.0), if t.ferramenta == f { 0.875 } else { 1.0 })
                            .margin(Thickness::new(0.0, 0.0, 0.0, if t.ferramenta == f { 4.0 } else { 0.0 }))
                            .into(),
                    )
                }
                Ferramenta::Borracha => ("Borracha", icone(glifo::BORRACHA, 16.0).into()),
            };
            let escolhida = t.ferramenta == f;
            let abre = escolhida && f != Ferramenta::Borracha;
            let botao = Button::new()
                .style(ButtonStyle::Subtle)
                .width(36.0)
                .height(36.0)
                .padding(0.0)
                .horizontal_content_alignment(HorizontalAlignment::Stretch)
                .vertical_content_alignment(VerticalAlignment::Stretch)
                .automation_name(if escolhida {
                    format!("{nome}, em uso")
                } else {
                    nome.to_string()
                })
                .content(
                    Border::new()
                        .corner_radius(4.0)
                        .border_brush(ThemeBrush::PrimaryText)
                        .border_thickness(if escolhida { 1.0 } else { 0.0 })
                        .content(
                            Grid::new().children((
                                figura,
                                icone(if abre { glifo::BAIXO } else { "" }, 8.0)
                                    .margin(Thickness::new(0.0, 0.0, 0.0, 1.0))
                                    .horizontal_alignment(HorizontalAlignment::Center)
                                    .vertical_alignment(VerticalAlignment::Bottom),
                            )),
                        ),
                );
            let botao = if abre {
                let p = &self.pontas[usize::from(f == Ferramenta::Marca)];
                botao.flyout_with(Flyout::rich(cartao_da_ponta(p, e)).placement(FlyoutPlacement::Bottom))
            } else {
                botao.on_click(ao(e, Acao::Ferramenta(f))).into()
            };
            keyed(format!("{nome}{abre}"), Border::new().content(botao))
        });
        Grid::new().keyed_children([keyed(
            "canetas",
            StackPanel::new()
                .orientation(Orientation::Horizontal)
                .spacing(4.0)
                .keyed_children(v),
        )])
    }

    /// À direita da barra de título.
    pub(super) fn salvar_da_edicao(&self, ed: &Editor, a: &Aberto, e: &Enviar) -> Vec<KeyedView> {
        if ed.tinta.is_some() {
            // Guarda o lugar do botão, para as canetas ficarem no meio da janela.
            return vec![keyed("lugar", Border::new().width(143.0).height(1.0))];
        }
        let mudou = !ed.edicao.vazia();
        let mut itens = Vec::new();
        itens.push(if mudou && a.ficha.is_some_and(|f| edicao::substitui(f.tipo)) {
            MenuItem::item("salvar", "Salvar")
        } else {
            MenuItem::disabled("salvar", "Salvar")
        });
        itens.push(MenuItem::item("copia", "Salvar como cópia"));
        itens.push(MenuItem::item("copiar", "Copiar imagem"));
        vec![keyed(
            if ed.gravando { "salvando" } else { "salvar" },
            DropDownButton::new()
                .is_enabled(ed.base.is_some() && !ed.gravando)
                .content(if ed.gravando { "Salvando…" } else { "Salvar" })
                .menu(
                    Menu::new(
                        itens,
                        e.callback(|k: Key| {
                            Message::Acao(if k == Key::from("salvar") {
                                Acao::Gravar(Destino::Original)
                            } else if k == Key::from("copia") {
                                Acao::Gravar(Destino::Copia)
                            } else {
                                Acao::CopiarImagem
                            })
                        }),
                    )
                    .placement(FlyoutPlacement::BottomEdgeAlignedRight),
                ),
        )]
    }

    /// Na primeira edição de um formato que não pode ser substituído.
    pub(super) fn aviso_da_copia(&self, e: &Enviar) -> Option<Grid> {
        let ed = self.editor.as_ref()?;
        let tipo = self.aberto.as_ref()?.ficha?.tipo;
        if self.dados.avisou_da_copia || ed.tinta.is_some() || edicao::substitui(tipo) {
            return None;
        }
        let t = format!(
            "Não é possível salvar fotos {} no formato original, portanto, você precisará salvar como cópia para manter \
             suas edições.",
            tipo.nome()
        );
        let c = cores(self.esquema);
        Some(
            Grid::new()
                .width(306.0)
                .margin(Thickness::new(0.0, 40.0, 40.0, 0.0))
                .horizontal_alignment(HorizontalAlignment::Right)
                .vertical_alignment(VerticalAlignment::Top)
                .children((
                    Border::new()
                        .margin(Thickness::new(0.0, 8.0, 0.0, 0.0))
                        .corner_radius(CANTO)
                        .background(c.grupo)
                        .border_brush(c.divisa)
                        .border_thickness(1.0)
                        .padding(12.0)
                        .content(
                            StackPanel::new().children((
                                texto("Salvar uma cópia após a edição", CORPO).font_weight(FontWeight::SEMI_BOLD),
                                texto(t, CORPO).text_wrapping(TextWrapping::Wrap),
                                Button::new()
                                    .margin(Thickness::new(0.0, 12.0, 0.0, 0.0))
                                    .horizontal_alignment(HorizontalAlignment::Stretch)
                                    .on_click(ao(e, Acao::SeiDaCopia))
                                    .content("Ok"),
                            )),
                        ),
                    // O bico, apontado para o botão Salvar. Cobre a borda de cima.
                    colorido(&[("M0 9L8 1L16 9Z", c.grupo)], (16.0, 10.0), 1.0)
                        .margin(Thickness::new(145.0, 0.0, 0.0, 0.0))
                        .horizontal_alignment(HorizontalAlignment::Left)
                        .vertical_alignment(VerticalAlignment::Top),
                )),
        )
    }

    pub(super) fn painel_da_edicao(&self, ed: &Editor, e: &Enviar, c: &Cores) -> Border {
        let aba = |x: Aba, g: &str, nome: &str| {
            keyed(
                nome,
                Button::new()
                    .style(ButtonStyle::Subtle)
                    .width(72.0)
                    .height(56.0)
                    .padding(0.0)
                    .vertical_content_alignment(VerticalAlignment::Top)
                    .automation_name(nome)
                    .on_click(ao(e, Acao::Aba(x)))
                    .content(
                        StackPanel::new().margin(Thickness::new(0.0, 6.0, 0.0, 0.0)).children((
                            desenho(g, 16.0),
                            texto(nome, LEGENDA)
                                .margin(Thickness::new(0.0, 6.0, 0.0, 6.0))
                                .horizontal_alignment(HorizontalAlignment::Center),
                            Border::new()
                                .background(ThemeBrush::Accent)
                                .opacity(if ed.aba == x { 1.0 } else { 0.0 })
                                .corner_radius(1.5)
                                .width(16.0)
                                .height(3.0),
                        )),
                    ),
            )
        };
        let corpo: View = match ed.aba {
            Aba::Recortar => aba_do_recorte(ed, e, c),
            Aba::Aprimorar => aba_de_aprimorar(ed, e, c),
            Aba::Estilizar => aba_dos_filtros(ed, e, c),
        };
        Border::new()
            .width(320.0)
            .margin(Thickness::new(0.0, 8.0, 16.0, 17.0))
            .corner_radius(CANTO)
            .background(c.barra)
            .content(
                Grid::new().rows([GridLength::Auto, GridLength::STAR]).children((
                    Border::new()
                        .height(77.0)
                        .border_brush(c.divisa)
                        .border_thickness(Thickness::new(0.0, 0.0, 0.0, 1.0))
                        .content(
                            StackPanel::new()
                                .orientation(Orientation::Horizontal)
                                .spacing(4.0)
                                .horizontal_alignment(HorizontalAlignment::Center)
                                .vertical_alignment(VerticalAlignment::Center)
                                .keyed_children([
                                    aba(Aba::Recortar, glifo::RECORTAR, "Recortar"),
                                    aba(Aba::Aprimorar, glifo::LUZ, "Aprimorar"),
                                    aba(Aba::Estilizar, glifo::PINCEL, "Estilizar"),
                                ]),
                        ),
                    Border::new()
                        .grid_row(1)
                        .is_hit_test_visible(!ed.gravando)
                        .content(Grid::new().keyed_children([keyed(format!("{:?}", ed.aba), corpo)])),
                )),
            )
    }

    pub(super) fn rodape_da_edicao(&self, a: &Aberto, e: &Enviar, c: &Cores) -> Border {
        let mut esquerda = Vec::new();
        let mut ligado = false;
        if let (Some(f), Some(foto), Some(ed)) = (&a.ficha, self.em_pe(), &self.editor) {
            let q = ed.edicao.recorte.unwrap_or(Quadro::inteiro(foto));
            esquerda = medidas(f, (q.largura, q.altura), false, c);
            ligado = ed.tinta.is_none();
        }
        barra(c).content(
            Grid::new().columns([GridLength::STAR, GridLength::Auto]).children((
                StackPanel::new()
                    .orientation(Orientation::Horizontal)
                    .margin(Thickness::new(12.0, 0.0, 0.0, 0.0))
                    .keyed_children(esquerda),
                rodape_do_zoom(a, e, c, false, ligado).grid_column(1),
            )),
        )
    }
}

/// Uma amostra do traço, como uma onda.
fn onda(espessura: f64, cor: Color) -> Image {
    const PASSOS: usize = 48;
    let (l, a) = (280.0, 56.0);
    let meia = espessura / 2.0;
    let ponto = |i: usize| {
        let t = i as f64 / PASSOS as f64;
        let fase = t * std::f64::consts::TAU;
        (18.0 + t * (l - 36.0), a / 2.0 - fase.sin() * 13.0)
    };
    // Discos emendados por faixas: a espessura não muda nas curvas.
    let mut d = String::from("F1");
    for i in 0..PASSOS {
        let ((x1, y1), (x2, y2)) = (ponto(i), ponto(i + 1));
        let n = (x2 - x1).hypot(y2 - y1);
        let (nx, ny) = (-(y2 - y1) / n * meia, (x2 - x1) / n * meia);
        d += &format!(
            "M{:.1} {:.1}L{:.1} {:.1}L{:.1} {:.1}L{:.1} {:.1}Z",
            x1 - nx,
            y1 - ny,
            x2 - nx,
            y2 - ny,
            x2 + nx,
            y2 + ny,
            x1 + nx,
            y1 + ny
        );
    }
    for i in 0..=PASSOS {
        let (x, y) = ponto(i);
        let (de, ate, r) = (x - meia, x + meia, meia);
        d += &format!("M{de:.1} {y:.1}A{r:.1} {r:.1} 0 1 1 {ate:.1} {y:.1}A{r:.1} {r:.1} 0 1 1 {de:.1} {y:.1}Z");
    }
    colorido(&[(&d, cor)], (l, a), 1.0)
}

/// O cartão da caneta ou do marca-texto.
fn cartao_da_ponta(p: &Ponta, e: &Enviar) -> StackPanel {
    let cor = |i: usize| {
        let (nome, cor) = TINTAS[i];
        let escolhida = p.cor == i;
        keyed(
            nome,
            Button::new()
                .style(ButtonStyle::Subtle)
                .grid_row((i / 6) as i32)
                .grid_column((i % 6) as i32)
                .width(40.0)
                .height(40.0)
                .padding(0.0)
                .automation_name(nome)
                .on_click(ao(e, Acao::CorDaTinta(i)))
                .content(
                    Border::new()
                        .width(38.0)
                        .height(38.0)
                        .corner_radius(19.0)
                        .border_brush(ThemeBrush::PrimaryText)
                        .border_thickness(if escolhida { 1.5 } else { 0.0 })
                        .content(
                            Border::new()
                                .width(32.0)
                                .height(32.0)
                                .corner_radius(16.0)
                                .background(cor)
                                .border_brush(Color::argb(0x60, 0x80, 0x80, 0x80))
                                .border_thickness(1.0),
                        ),
                )
                .tooltip(nome),
        )
    };
    let estilo = |i: usize| {
        let (nome, g, ..) = ESTILOS[i];
        keyed(
            nome,
            Button::new()
                .style(ButtonStyle::Subtle)
                .width(36.0)
                .height(36.0)
                .padding(0.0)
                .horizontal_content_alignment(HorizontalAlignment::Stretch)
                .vertical_content_alignment(VerticalAlignment::Stretch)
                .automation_name(nome)
                .on_click(ao(e, Acao::EstiloDaTinta(i)))
                .content(
                    Border::new()
                        .corner_radius(4.0)
                        .border_brush(ThemeBrush::PrimaryText)
                        .border_thickness(if p.estilo == i { 1.0 } else { 0.0 })
                        .content(Grid::new().keyed_children([keyed(nome, desenho(g, 16.0))])),
                )
                .tooltip(nome),
        )
    };
    StackPanel::new().width(288.0).spacing(12.0).children((
        texto("Cores", CORPO),
        Grid::new()
            .columns([GridLength::Pixel(48.0); 6])
            .rows([GridLength::Pixel(48.0); 5])
            .margin(Thickness::new(-4.0, -4.0, 0.0, 0.0))
            .keyed_children((0..TINTAS.len()).map(cor)),
        texto("Tamanho", CORPO),
        onda(p.largura.max(1.5) * 0.8, TINTAS[p.cor].1),
        Slider::new()
            .minimum(1.0)
            .maximum(30.0)
            .step_frequency(1.0)
            .value(p.largura)
            .automation_name("Tamanho")
            .on_value_changed(e.callback(|v: f64| Message::Acao(Acao::LarguraDaTinta(v)))),
        texto("Estilo de desenho", CORPO),
        StackPanel::new()
            .orientation(Orientation::Horizontal)
            .spacing(12.0)
            .keyed_children((0..ESTILOS.len()).map(estilo)),
    ))
}

fn aba_do_recorte(ed: &Editor, e: &Enviar, c: &Cores) -> View {
    let virar = |i: i32, g: &str, nome: &str, giros: u8, espelhar: bool| {
        Button::new()
            .style(ButtonStyle::Subtle)
            .grid_column(i)
            .height(48.0)
            .padding(0.0)
            .horizontal_alignment(HorizontalAlignment::Stretch)
            .automation_name(nome)
            .on_click(ao(e, Acao::Virar { giros, espelhar }))
            .content(desenho(g, 16.0))
            .tooltip(nome)
    };
    let proporcao = |i: usize| {
        let (nome, p) = PROPORCOES[i];
        let escolhida = ed.proporcao == i;
        let figura: View = match i {
            0 => desenho(glifo::REDIMENSIONAR, 16.0),
            1 => desenho(glifo::FOTOS, 16.0),
            _ => {
                // Um retângulo com a forma que o recorte terá.
                let (l, a) = if p >= 1.0 { (16.0, 16.0 / p) } else { (16.0 * p, 16.0) };
                Border::new()
                    .width(l)
                    .height(a)
                    .corner_radius(2.5)
                    .border_brush(ThemeBrush::PrimaryText)
                    .border_thickness(1.0)
                    .into()
            }
        };
        keyed(
            i,
            Button::new()
                .style(ButtonStyle::Subtle)
                .grid_row((i / 4) as i32)
                .grid_column((i % 4) as i32)
                .height(if i < 4 { 72.0 } else { 56.0 })
                .padding(0.0)
                .horizontal_alignment(HorizontalAlignment::Stretch)
                .horizontal_content_alignment(HorizontalAlignment::Stretch)
                .vertical_content_alignment(VerticalAlignment::Stretch)
                .automation_name(nome)
                .on_click(ao(e, Acao::Proporcao(i)))
                .content(
                    Border::new()
                        .corner_radius(4.0)
                        .border_brush(ThemeBrush::Accent)
                        .border_thickness(if escolhida { 2.0 } else { 0.0 })
                        .background(if escolhida { c.grupo } else { Color::transparent() })
                        .content(
                            StackPanel::new()
                                .spacing(5.0)
                                .margin(Thickness::new(0.0, if escolhida { 10.0 } else { 12.0 }, 0.0, 0.0))
                                .children((
                                    Grid::new().height(16.0).keyed_children([keyed("figura", figura)]),
                                    texto(nome, LEGENDA)
                                        .max_width(56.0)
                                        .text_wrapping(TextWrapping::Wrap)
                                        .text_alignment(TextAlignment::Center)
                                        .horizontal_alignment(HorizontalAlignment::Center),
                                )),
                        ),
                ),
        )
    };
    // As marcas da régua, a cada 15 graus. O botão não chega até as pontas da barra.
    let marcas = (0..7).map(|i| {
        let coluna = Border::new()
            .grid_column(i)
            .width(1.0)
            .height(4.0)
            .background(ThemeBrush::PrimaryText)
            .opacity(0.6);
        keyed(i as usize, coluna)
    });
    rolagem(
        StackPanel::new()
            .margin(Thickness::new(16.0, 16.0, 16.0, 16.0))
            .children((
                Grid::new().columns([GridLength::STAR, GridLength::Auto]).children((
                    texto("Endireitar", CORPO),
                    texto(format!("{}°", ed.edicao.angulo).replace('.', ","), CORPO)
                        .grid_column(1)
                        .foreground(c.fraco),
                )),
                Slider::new()
                    .minimum(-45.0)
                    .maximum(45.0)
                    .step_frequency(0.5)
                    .margin(Thickness::new(0.0, 4.0, 0.0, 0.0))
                    .value(ed.edicao.angulo)
                    .automation_name("Endireitar")
                    .on_value_changed(e.callback(|v: f64| Message::Acao(Acao::Endireitar(v)))),
                Grid::new()
                    .margin(Thickness::new(-9.0, -11.0, -9.0, 0.0))
                    .columns([GridLength::STAR; 7])
                    .keyed_children(marcas),
                texto("Girar", CORPO).margin(Thickness::new(0.0, 23.0, 0.0, 8.0)),
                Grid::new().columns([GridLength::STAR; 4]).children((
                    virar(0, glifo::GIRAR_ESQUERDA, "Girar para a esquerda", 3, false),
                    virar(1, glifo::GIRAR_DIREITA, "Girar para a direita", 1, false),
                    virar(2, glifo::ESPELHAR_H, "Inverter horizontalmente", 0, true),
                    // De ponta-cabeça é o espelho depois de meia volta.
                    virar(3, glifo::ESPELHAR_V, "Inverter verticalmente", 2, true),
                )),
                texto("Taxa de proporção", CORPO).margin(Thickness::new(0.0, 15.0, 0.0, 10.0)),
                Grid::new()
                    .columns([GridLength::STAR; 4])
                    .rows([GridLength::Auto; 4])
                    .keyed_children((0..PROPORCOES.len()).map(proporcao)),
            )),
    )
    .into()
}

/// Um grupo que abre e fecha.
fn grupo(ed: &Editor, n: usize, g: &str, nome: &str, conteudo: impl Into<View>, e: &Enviar, c: &Cores) -> KeyedView {
    let aberto = ed.abertos[n];
    let raio = if aberto {
        CornerRadius::new(4.0, 4.0, 0.0, 0.0)
    } else {
        CornerRadius::uniform(4.0)
    };
    let mut v = vec![keyed(
        "alto",
        Border::new().background(c.grupo).corner_radius(raio).content(
            Button::new()
                .style(ButtonStyle::Subtle)
                .height(38.0)
                .padding(Thickness::new(15.0, 0.0, 16.0, 0.0))
                .horizontal_alignment(HorizontalAlignment::Stretch)
                .horizontal_content_alignment(HorizontalAlignment::Stretch)
                .automation_name(format!("{nome}, {}", if aberto { "aberto" } else { "fechado" }))
                .on_click(ao(e, Acao::Abrir(n, !aberto)))
                .content(Grid::new().columns([GridLength::STAR, GridLength::Auto]).children((
                    rotulado(g, nome),
                    icone(if aberto { glifo::CIMA } else { glifo::BAIXO }, 12.0).grid_column(1),
                ))),
        ),
    )];
    if aberto {
        v.push(keyed(
            "corpo",
            Border::new()
                .background(c.dentro)
                .corner_radius(CornerRadius::new(0.0, 0.0, 4.0, 4.0))
                .margin(Thickness::new(0.0, 1.0, 0.0, 0.0))
                .content(conteudo),
        ));
    }
    keyed(nome, StackPanel::new().keyed_children(v))
}

fn grupos(v: Vec<KeyedView>) -> View {
    rolagem(
        StackPanel::new()
            .spacing(10.0)
            .margin(Thickness::new(9.0, 12.0, 9.0, 12.0))
            .keyed_children(v),
    )
    .into()
}

fn aba_de_aprimorar(ed: &Editor, e: &Enviar, c: &Cores) -> View {
    let linhas = |quais: std::ops::Range<usize>| {
        let v = quais.map(|i| {
            let (nome, g, ler, _) = CONTROLES[i];
            let v = ler(&ed.edicao.ajustes);
            keyed(
                nome,
                StackPanel::new().height(63.0).children((
                    Grid::new().columns([GridLength::STAR, GridLength::Auto]).children((
                        rotulado(g, nome),
                        texto(format!("{v:.0}"), CORPO).grid_column(1).foreground(c.fraco),
                    )),
                    Slider::new()
                        .minimum(-100.0)
                        .maximum(100.0)
                        .step_frequency(1.0)
                        .value(f64::from(v))
                        .automation_name(nome)
                        .on_value_changed(e.callback(move |v: f64| Message::Acao(Acao::Ajuste(i, v as f32)))),
                )),
            )
        });
        StackPanel::new()
            .margin(Thickness::new(16.0, 12.0, 16.0, 4.0))
            .keyed_children(v)
    };
    grupos(vec![
        grupo(ed, 0, glifo::CLARO, "Claro", linhas(0..DA_LUZ), e, c),
        grupo(ed, 1, glifo::COR, "Cor", linhas(DA_LUZ..CONTROLES.len()), e, c),
    ])
}

fn aba_dos_filtros(ed: &Editor, e: &Enviar, c: &Cores) -> View {
    let todos = ed.todos_os_filtros;
    let quantos = if todos { FILTROS.len() } else { 8 };
    let cartoes = FILTROS.iter().enumerate().take(quantos).map(|(i, (nome, _))| {
        let escolhido = ed.edicao.filtro == i;
        let amostra: View = match ed.amostras.get(i) {
            Some(b) => Image::new()
                .source_data(EncodedImage::new(Arc::clone(b)))
                .stretch(Stretch::UniformToFill)
                .horizontal_alignment(HorizontalAlignment::Center)
                .vertical_alignment(VerticalAlignment::Center)
                .into(),
            None => Border::new().into(),
        };
        let rotulo = texto(*nome, LEGENDA)
            .line_height(16.0)
            .max_width(68.0)
            .max_lines(2)
            .text_wrapping(TextWrapping::Wrap)
            .text_alignment(TextAlignment::Center)
            .horizontal_alignment(HorizontalAlignment::Center);
        let rotulo = if escolhido {
            rotulo.font_weight(FontWeight::SEMI_BOLD)
        } else {
            rotulo
        };
        keyed(
            *nome,
            Button::new()
                .grid_row((i / 4) as i32)
                .grid_column((i % 4) as i32)
                .style(ButtonStyle::Subtle)
                .width(72.0)
                .height(116.0)
                .padding(0.0)
                .vertical_content_alignment(VerticalAlignment::Top)
                .automation_name(*nome)
                .on_click(ao(e, Acao::Filtro(i)))
                .content(
                    StackPanel::new()
                        .spacing(8.0)
                        .margin(Thickness::new(0.0, 8.0, 0.0, 0.0))
                        .children((
                            Border::new().width(56.0).height(56.0).corner_radius(4.0).content(
                                Grid::new().children((
                                    amostra,
                                    Border::new()
                                        .corner_radius(4.0)
                                        .border_thickness(if escolhido { 2.0 } else { 0.0 })
                                        .border_brush(ThemeBrush::Accent),
                                )),
                            ),
                            rotulo,
                        )),
                )
                .tooltip(*nome),
        )
    });
    let mais = Button::new()
        .style(ButtonStyle::Subtle)
        .height(32.0)
        .margin(Thickness::new(0.0, 0.0, 0.0, 6.0))
        .horizontal_alignment(HorizontalAlignment::Center)
        .automation_name(if todos { "Menos filtros" } else { "Mais filtros" })
        .on_click(ao(e, Acao::MaisFiltros))
        .content(
            StackPanel::new()
                .orientation(Orientation::Horizontal)
                .spacing(8.0)
                .children((
                    texto(if todos { "Menos" } else { "Mais" }, CORPO),
                    icone(if todos { glifo::CIMA } else { glifo::BAIXO }, 10.0),
                )),
        );
    let corpo = StackPanel::new().margin(Thickness::new(7.0, 8.0, 7.0, 0.0)).children((
        Grid::new()
            .columns([GridLength::Pixel(72.0); 4])
            .rows([GridLength::Auto; 4])
            .keyed_children(cartoes),
        mais,
    ));
    grupos(vec![grupo(ed, 2, glifo::FILTROS, "Filtros", corpo, e, c)])
}
