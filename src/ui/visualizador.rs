//! A foto aberta: barra de ferramentas, imagem, informações e a tira de miniaturas.

use super::galeria::{lado, miniatura};
use super::tema::*;
use super::{Acao, Enviar, Janela, Message, Pergunta, Redimensionar, ao};
use crate::{impressao, roda, sistema};
use nucleo::acervo::{self, Acervo};
use nucleo::decod::{self, Orientacao};
use nucleo::miniaturas::{self, Bytes, Chave};
use nucleo::propriedades::{self, Detalhes};
use nucleo::recorte::{Alca, Quadro};
use nucleo::tela::{Corrente, Moldura};
use nucleo::visor::{Evento, Ficha, Visor, proteger};
use nucleo::vista::Regra;
use nucleo::{arquivo, desenho, giro, tempo};
use std::cell::{Cell, RefCell};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;
use windows_reactor::*;

/// Os controles somem depois deste tempo sem o mouse mexer, em tela cheia.
const PARADO: Duration = Duration::from_millis(2500);
const TIRA: f64 = 98.0;
const QUADRO: (f64, f64) = (96.0, 72.0);
const VAO: f64 = 4.0;
const PASSO_DA_TIRA: f64 = QUADRO.0 + VAO;
const MARGEM_DA_TIRA: f64 = 8.0;
const RODAPE: f64 = 32.0;
/// Em volta da foto no recorte, para as alças caberem por fora.
const FOLGA: f64 = 24.0;
/// Zoom do fim da barra deslizante.
const ZOOM_MAIOR: f64 = 8.0;
/// Um passo da roda ou das teclas de zoom.
const PASSO: f64 = 1.25;

/// As fotos entre as quais se passa.
#[derive(Clone)]
pub enum Lista {
    /// A mesma lista da galeria, sem copiar os caminhos.
    Acervo(Arc<Acervo>, Rc<Vec<u32>>),
    Caminhos(Vec<PathBuf>),
}

impl Lista {
    fn len(&self) -> usize {
        match self {
            Self::Acervo(_, v) => v.len(),
            Self::Caminhos(v) => v.len(),
        }
    }

    fn caminho(&self, i: usize) -> PathBuf {
        match self {
            Self::Acervo(a, v) => a.caminho(v[i] as usize),
            Self::Caminhos(v) => v[i].clone(),
        }
    }

    fn tirar(&mut self, fora: &[PathBuf]) {
        match self {
            Self::Acervo(a, v) => {
                let a = Arc::clone(a);
                Rc::make_mut(v).retain(|&i| !fora.contains(&a.caminho(i as usize)));
            }
            Self::Caminhos(v) => v.retain(|p| !fora.contains(p)),
        }
    }

    fn mudar(&mut self, f: impl FnOnce(&mut Vec<PathBuf>)) {
        let mut v: Vec<PathBuf> = (0..self.len()).map(|i| self.caminho(i)).collect();
        f(&mut v);
        *self = Self::Caminhos(v);
    }

    fn por(&mut self, i: usize, p: PathBuf) {
        self.mudar(|v| v.insert(i, p));
    }

    fn trocar(&mut self, i: usize, p: PathBuf) {
        self.mudar(|v| v[i] = p);
    }
}

type Recortando = (Quadro, Option<f64>, (f64, f64));
type Pega = (Alca, Quadro, (f64, f64));

/// O que o mouse faz sobre a foto. Arrastar não passa pela janela: vai direto para a tela.
pub struct Toque {
    visor: Rc<Visor>,
    pub escala: Cell<f64>,
    ponteiro: Cell<Option<(f64, f64)>>,
    /// Onde o arrasto estava, em pixels.
    pego: Cell<Option<(f64, f64)>>,
    /// Na edição: o quadro, a proporção presa e o tamanho da foto em pé.
    pub recorte: RefCell<Option<Recortando>>,
    /// A alça pega, o quadro de antes e onde o mouse estava, em pontos da foto.
    alca: Cell<Option<Pega>>,
    /// Com a caneta na mão: se ela está apertada.
    pub riscando: Cell<Option<bool>>,
}

impl Toque {
    fn px(&self, p: &PointerEventInfo) -> (f64, f64) {
        (p.x * self.escala.get(), p.y * self.escala.get())
    }

    /// O ponto da foto por onde a caneta passou, se ela estiver em uso.
    fn apertou(&self, p: &PointerEventInfo) -> Option<(f64, f64)> {
        if !p.is_left_button_pressed {
            return None;
        }
        let px = self.px(p);
        if self.riscando.get().is_some() {
            self.riscando.set(Some(true));
            return self.visor.tela().vista().map(|v| v.na_foto(px));
        }
        if let (Some((q, ..)), Some(v)) = (&*self.recorte.borrow(), self.visor.tela().vista()) {
            let ponto = v.na_foto(px);
            self.alca
                .set(q.alca(ponto, 16.0 * self.escala.get() / v.zoom).map(|a| (a, *q, ponto)));
            return None;
        }
        self.pego.set(Some(px));
        None
    }

    fn moveu(&self, p: &PointerEventInfo) -> Option<(f64, f64)> {
        let px = self.px(p);
        self.ponteiro.set(Some(px));
        if self.riscando.get() == Some(true) {
            return self.visor.tela().vista().map(|v| v.na_foto(px));
        }
        if let Some((alca, antes, de)) = self.alca.get() {
            if let (Some((q, proporcao, foto)), Some(v)) = (&mut *self.recorte.borrow_mut(), self.visor.tela().vista())
            {
                let a = v.na_foto(px);
                *q = antes.mover(alca, (a.0 - de.0, a.1 - de.1), *foto, *proporcao);
                self.visor.recorte(Some(*q), Moldura::Linhas);
            }
        } else if let Some((x, y)) = self.pego.get()
            && p.is_left_button_pressed
        {
            self.visor.tela().arrastar(px.0 - x, px.1 - y);
            self.pego.set(Some(px));
        }
        None
    }

    /// O que acabou ao soltar o botão.
    fn soltou(&self) -> Message {
        self.pego.set(None);
        if self.riscando.get() == Some(true) {
            self.riscando.set(Some(false));
            return Message::Riscou(None);
        }
        if self.alca.take().is_some() {
            Message::Recortou
        } else {
            Message::Nada
        }
    }
}

pub struct Aberto {
    pub visor: Rc<Visor>,
    pub toque: Rc<Toque>,
    corrente: Option<Corrente>,
    /// Muda a cada superfície de desenho nova.
    superficie: u32,
    /// Antes de saber o tamanho da área da foto, não há como lê-la na medida certa.
    medido: bool,
    painel: ElementRef<SwapChainPanel>,
    foco: ElementRef<Button>,
    pub lista: Lista,
    pub atual: usize,
    pub id: u64,
    pub ficha: Option<Ficha>,
    /// A do arquivo mais os giros feitos aqui.
    pub orientacao: Orientacao,
    falha: Option<String>,
    zoom: f64,
    ajustada: bool,
    pub cheia: bool,
    apresentando: Option<ComponentTimer>,
    info: bool,
    detalhes: Option<(Detalhes, Option<Bytes>)>,
    /// A data virou botões que abrem as rodas.
    mudando_data: bool,
    data: ElementRef<Button>,
    hora: ElementRef<Button>,
    pelicula: ElementRef<ScrollView>,
    /// Onde a película está.
    tira: ScrollViewMetrics,
    controles: bool,
    /// O mouse está sobre a área da foto.
    sobre: bool,
    mexeu: Option<ComponentTimer>,
}

impl Aberto {
    /// Rola a película até a foto atual ficar no meio.
    fn centrar_tira(&self, anima: bool) {
        let vista = self.tira.viewport_width;
        let meio = PASSO_DA_TIRA * self.atual as f64 + QUADRO.0 / 2.0 + MARGEM_DA_TIRA;
        let lugar = (meio - vista / 2.0).clamp(0.0, (self.tira.extent_width - vista).max(0.0));
        if vista > 0.0 && (lugar - self.tira.horizontal_offset).abs() > 1.0 {
            _ = self.pelicula.request_scroll_to(lugar, 0.0, anima, |_| {});
        }
    }

    /// A que aparece no painel: quando foi tirada ou, sem isso, modificada.
    fn momento(&self) -> Option<i64> {
        self.detalhes
            .as_ref()?
            .0
            .tirada
            .or_else(|| std::fs::metadata(self.caminho()).ok().map(|m| acervo::modificacao(&m)))
    }

    pub fn caminho(&self) -> PathBuf {
        self.lista.caminho(self.atual)
    }

    pub fn nome(&self) -> String {
        self.caminho()
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned()
    }
}

/// O que a tecla faz com uma foto aberta. Na edição, só as que não atrapalham os controles dela.
pub fn tecla(k: VirtualKey, ctrl: bool, shift: bool, editando: bool) -> Option<Acao> {
    const F2: VirtualKey = VirtualKey(0x71);
    const F5: VirtualKey = VirtualKey(0x74);
    const F11: VirtualKey = VirtualKey(0x7a);
    const MAIS: [VirtualKey; 2] = [VirtualKey(0xbb), VirtualKey(0x6b)];
    const MENOS: [VirtualKey; 2] = [VirtualKey(0xbd), VirtualKey(0x6d)];
    const ZERO: [VirtualKey; 2] = [VirtualKey(0x30), VirtualKey(0x60)];
    const UM: [VirtualKey; 2] = [VirtualKey(0x31), VirtualKey(0x61)];
    Some(match k {
        VirtualKey::ESCAPE => Acao::Voltar,
        k if MAIS.contains(&k) => Acao::Ampliar(PASSO),
        k if MENOS.contains(&k) => Acao::Ampliar(1.0 / PASSO),
        k if ctrl && ZERO.contains(&k) => Acao::Ajustar,
        k if ctrl && UM.contains(&k) => Acao::Real,
        VirtualKey::Z if ctrl && editando => {
            if shift {
                Acao::Refazer
            } else {
                Acao::Desfazer
            }
        }
        VirtualKey::Y if ctrl && editando => Acao::Refazer,
        VirtualKey::C if ctrl && editando => Acao::CopiarImagem,
        _ if editando => return None,
        VirtualKey::LEFT | VirtualKey::PAGE_UP => Acao::Passar(-1),
        VirtualKey::RIGHT | VirtualKey::PAGE_DOWN => Acao::Passar(1),
        VirtualKey::HOME => Acao::IrPara(0),
        VirtualKey::END => Acao::IrPara(usize::MAX),
        VirtualKey::DELETE => Acao::Excluir,
        VirtualKey::C if ctrl && shift => Acao::CopiarCaminho,
        VirtualKey::C if ctrl => Acao::Copiar,
        VirtualKey::E if ctrl => Acao::Editar,
        VirtualKey::R if ctrl => Acao::Girar,
        VirtualKey::P if ctrl => Acao::Imprimir,
        VirtualKey::O if ctrl => Acao::EscolherArquivo,
        VirtualKey::S if ctrl => Acao::SalvarComo,
        VirtualKey::D if ctrl => Acao::Favoritar,
        VirtualKey::L if ctrl => Acao::TelaDeBloqueio,
        VirtualKey::B if ctrl => Acao::PapelDeParede,
        VirtualKey::F if !ctrl => Acao::Pelicula,
        VirtualKey::I if !ctrl => Acao::Info,
        F2 => Acao::Renomear,
        F5 => Acao::Apresentar,
        F11 => Acao::Cheia,
        _ => return None,
    })
}

/// `62 KB` ou `3,4 MB`.
pub fn tamanho(b: u64) -> String {
    let b = b as f64;
    if b < 1e6 {
        return format!("{:.0} KB", (b / 1024.0).floor().max(1.0));
    }
    let (v, u) = match b {
        b if b >= 1e9 => (b / f64::from(1 << 30), "GB"),
        b => (b / f64::from(1 << 20), "MB"),
    };
    format!("{v:.1} {u}").replace('.', ",")
}

impl Janela {
    /// A roda e o estado da janela chegam fora do windows-reactor.
    pub(super) fn seguir_janela(&self, context: &ComponentContext<Self>) {
        let c = context.completion();
        let c2 = context.completion();
        sistema::seguir_a_janela(
            self.janela,
            move |sim| _ = c.clone().complete(Message::Minimizou(sim)),
            move || _ = c2.clone().complete(Message::Focou),
        );
        self.seguir_roda(context);
    }

    /// Como a foto se ajusta à janela agora.
    pub(super) fn regrar(&self) {
        let Some(a) = &self.aberto else { return };
        let recortando = self.editor.as_ref().is_some_and(|e| e.recortando());
        a.visor.tela().regrar(Regra {
            aumenta: self.dados.encher,
            encolhe: self.editor.is_none(),
            folga: if recortando { FOLGA * a.toque.escala.get() } else { 0.0 },
        });
    }

    pub(super) fn seguir_roda(&self, context: &ComponentContext<Self>) {
        let toque = self.aberto.as_ref().map(|a| Rc::downgrade(&a.toque));
        let (passa, c) = (self.dados.roda_passa, context.completion());
        roda::seguir(move |g| {
            let Some(t) = toque.as_ref().and_then(std::rc::Weak::upgrade) else {
                return false;
            };
            // Só a área da foto tem o tamanho da tela de desenho; sobre o resto, a roda não é dela. A posição vem
            // com o giro, porque o mouse pode nem ter se mexido desde que a foto abriu.
            let (e, tela) = (t.escala.get(), t.visor.tela());
            let (l, h) = tela.tamanho();
            if (g.tamanho.0 * e - f64::from(l)).abs() > 2.0 || (g.tamanho.1 * e - f64::from(h)).abs() > 2.0 {
                // Uma área que só rola na horizontal não usa a roda comum.
                _ = c.clone().complete(Message::RolarTira(g.voltas, g.altura));
                return false;
            }
            if t.riscando.get().is_some() {
                return false;
            }
            if passa && !sistema::ctrl() && t.recorte.borrow().is_none() {
                _ = c.clone().complete(Message::Rodou(g.voltas));
            } else {
                tela.ampliar(PASSO.powf(g.voltas), Some((g.ponto.0 * e, g.ponto.1 * e)));
            }
            true
        });
    }

    pub(super) fn abrir_arquivo(&mut self, p: PathBuf, context: &ComponentContext<Self>) {
        self.abrir_lista(Lista::Caminhos(vec![p.clone()]), 0, context);
        // As outras da pasta vêm depois: uma pasta grande não atrasa a foto pedida.
        let c = context.completion();
        std::thread::spawn(move || {
            let v = acervo::vizinhas(&p);
            _ = c.complete(Message::Vizinhas(p, v));
        });
    }

    pub(super) fn abrir_lista(&mut self, lista: Lista, atual: usize, context: &ComponentContext<Self>) {
        self.editor = None;
        if let Some(a) = &mut self.aberto {
            (a.lista, a.atual) = (lista, atual);
        } else {
            let c = context.completion();
            let visor = Rc::new(Visor::novo(self.fundo(), move |ev| {
                _ = c.clone().complete(Message::Visor(ev))
            }));
            self.aberto = Some(Aberto {
                toque: Rc::new(Toque {
                    visor: Rc::clone(&visor),
                    escala: Cell::new(self.escala),
                    ponteiro: Cell::default(),
                    pego: Cell::default(),
                    recorte: RefCell::default(),
                    alca: Cell::default(),
                    riscando: Cell::default(),
                }),
                visor,
                corrente: None,
                superficie: 0,
                medido: false,
                painel: ElementRef::new(),
                foco: ElementRef::new(),
                lista,
                atual,
                id: 0,
                ficha: None,
                orientacao: Orientacao::default(),
                falha: None,
                zoom: 1.0,
                ajustada: true,
                cheia: false,
                apresentando: None,
                info: false,
                detalhes: None,
                mudando_data: false,
                data: ElementRef::new(),
                hora: ElementRef::new(),
                pelicula: ElementRef::new(),
                tira: ScrollViewMetrics::default(),
                controles: true,
                sobre: false,
                mexeu: None,
            });
            self.regrar();
            if self.janela != 0 {
                self.seguir_roda(context);
            }
        }
        self.mostrar_atual(1, context);
    }

    /// Lê a foto atual. `sentido` diz qual das vizinhas adiantar.
    pub(super) fn mostrar_atual(&mut self, sentido: i64, context: &ComponentContext<Self>) {
        let Some(a) = &mut self.aberto else { return };
        a.id += 1;
        (a.ficha, a.falha, a.detalhes) = (None, None, None);
        a.mudando_data = false;
        a.toque.recorte.replace(None);
        a.centrar_tira(true);
        if !a.medido {
            return;
        }
        let proxima = a.atual as i64 + sentido;
        let vizinha = (0..a.lista.len() as i64)
            .contains(&proxima)
            .then(|| a.lista.caminho(proxima as usize));
        a.visor.abrir(a.id, a.caminho(), vizinha);
        if a.info {
            self.ler_detalhes(context);
        }
    }

    fn ler_detalhes(&self, context: &ComponentContext<Self>) {
        let Some(a) = &self.aberto else { return };
        let (id, p, c) = (a.id, a.caminho(), context.completion());
        std::thread::spawn(move || {
            let pequena = proteger(|| decod::abrir(&p, Some((512, 512))));
            let h = pequena
                .ok()
                .and_then(|a| miniaturas::codificar(&desenho::histograma(&a.imagem, 580, 280)));
            _ = c.complete(Message::Detalhes(id, Box::new(propriedades::detalhes(&p)), h));
        });
    }

    /// Leva o teclado para a foto.
    pub(super) fn focar(&self) {
        if let Some(a) = &self.aberto {
            _ = a.foco.request_focus();
        }
    }

    pub(super) fn fechar_foto(&mut self, context: &ComponentContext<Self>) {
        if self.editor.is_some() {
            self.voltar_da_edicao(context);
            return;
        }
        let Some(a) = &mut self.aberto else { return };
        if a.cheia {
            a.cheia = false;
            a.apresentando = None;
            a.controles = true;
            sistema::tela_cheia(self.janela, false);
            sistema::manter_acesa(false);
            return;
        }
        // Quem veio do Explorador volta para ele, como no Fotos.
        if !self.galeria_pedida {
            sistema::fechar(self.janela);
            return;
        }
        self.aberto = None;
        self.seguir_roda(context);
        self.pedir_galeria(context);
        self.filtrar();
    }

    /// Fotos excluídas saem da lista; a seguinte toma o lugar.
    pub(super) fn tirar(&mut self, v: &[PathBuf], context: &ComponentContext<Self>) {
        self.mudar_favoritos(v);
        let Some(a) = &mut self.aberto else { return };
        let mostrada = a.caminho();
        a.lista.tirar(v);
        let n = a.lista.len();
        if n == 0 {
            if a.cheia {
                self.fechar_foto(context);
            }
            self.fechar_foto(context);
        } else if v.contains(&mostrada) {
            a.atual = a.atual.min(n - 1);
            self.mostrar_atual(1, context);
        }
    }

    fn mudar_favoritos(&mut self, fora: &[PathBuf]) {
        if fora.iter().any(|p| self.dados.favoritos.contains(p)) {
            self.mudar_dados(|d| d.favoritos.retain(|p| !fora.contains(p)));
        }
    }

    fn passar(&mut self, n: i64, volta: bool, context: &ComponentContext<Self>) {
        let Some(a) = &mut self.aberto else { return };
        let total = a.lista.len() as i64;
        let novo = a.atual as i64 + n;
        let novo = if volta {
            novo.rem_euclid(total)
        } else {
            novo.clamp(0, total - 1)
        };
        if novo != a.atual as i64 {
            a.atual = novo as usize;
            self.mostrar_atual(n.signum(), context);
        }
        self.marcar_slide(context);
    }

    /// Reinicia a contagem da apresentação.
    fn marcar_slide(&mut self, context: &ComponentContext<Self>) {
        let prazo = Duration::from_secs(u64::from(self.dados.apresentacao.max(1)));
        if let Some(a) = &mut self.aberto
            && a.apresentando.is_some()
        {
            a.apresentando = Some(context.set_timeout(prazo, Message::Slide(a.id)));
        }
    }

    fn mostrar_controles(&mut self, context: &ComponentContext<Self>) {
        if let Some(a) = &mut self.aberto {
            a.controles = true;
            a.mexeu = a.cheia.then(|| context.set_timeout(PARADO, Message::Esconder));
        }
    }

    pub(super) fn no_visor(&mut self, m: Message, context: &ComponentContext<Self>) {
        match m {
            Message::GiroGravado(r) => {
                self.girando = false;
                if let Err(e) = r {
                    self.avisar(InfoBarSeverity::Error, format!("O giro não foi gravado: {e}."));
                }
                self.gravar_giros(context);
                return;
            }
            Message::DataGravada(id, r) => {
                self.girando = false;
                match r {
                    Ok(()) if self.aberto.as_ref().is_some_and(|a| a.id == id) => self.ler_detalhes(context),
                    Ok(()) => {}
                    Err(e) => self.avisar(InfoBarSeverity::Error, format!("A data não foi gravada: {e}.")),
                }
                self.gravar_giros(context);
                return;
            }
            Message::Gravou(p, d, r) => return self.gravou(p, d, r, context),
            Message::Exportou(Ok(p)) => {
                let nome = p.file_name().unwrap_or_default().to_string_lossy();
                self.avisar(InfoBarSeverity::Success, format!("Salva como {nome}."));
                return;
            }
            Message::Exportou(Err(e)) => {
                self.avisar(InfoBarSeverity::Error, format!("A foto não foi salva: {e}."));
                return;
            }
            _ => {}
        }
        let Some(a) = &mut self.aberto else { return };
        match m {
            Message::Visor(Evento::Corrente(c)) => {
                // Uma segunda superfície quer dizer que a placa de vídeo reiniciou: a foto se perdeu com ela.
                let reiniciou = a.corrente.replace(c).is_some();
                a.superficie += 1;
                if reiniciou {
                    self.editor = None;
                    self.mostrar_atual(1, context);
                }
            }
            Message::Visor(Evento::Zoom(z, ajustada)) => (a.zoom, a.ajustada) = (z, ajustada),
            Message::Visor(Evento::Aberta(f)) if f.id == a.id => {
                a.ficha = Some(f);
                a.orientacao = f.orientacao;
            }
            Message::Visor(Evento::Falhou(id, f)) if id == a.id => {
                a.visor.tela().limpar();
                a.falha = Some(f.to_string());
            }
            Message::Visor(Evento::SemTela(t)) => a.falha = Some(format!("A placa de vídeo não respondeu: {t}")),
            Message::Medida(t, e) => {
                let mudou = a.toque.escala.replace(f64::from(e.0)) != f64::from(e.0);
                a.visor.tela().redimensionar(t, e);
                // A primeira medida pode vir antes de a área ter tamanho.
                let primeira = t.0 > 1 && t.1 > 1 && !std::mem::replace(&mut a.medido, true);
                if mudou {
                    self.regrar();
                }
                if primeira {
                    self.mostrar_atual(1, context);
                }
            }
            Message::Vizinhas(p, v) => {
                if matches!(&a.lista, Lista::Caminhos(l) if l.len() == 1) && a.caminho() == p {
                    a.atual = v.iter().position(|o| *o == p).unwrap_or(0);
                    a.lista = Lista::Caminhos(v);
                }
            }
            Message::Detalhes(id, d, h) if id == a.id => a.detalhes = Some((*d, h)),
            Message::NovaData(id, t) if id == a.id => {
                let p = a.caminho();
                if let Some((d, _)) = &mut a.detalhes {
                    d.tirada = Some(t);
                }
                self.datas.retain(|d| d.1 != p);
                self.datas.push((id, p, t));
                self.gravar_giros(context);
            }
            Message::Tira(m) => {
                let antes = std::mem::replace(&mut a.tira, m);
                // Ao aparecer, ou quando a janela ou a lista mudam de tamanho.
                if (antes.viewport_width, antes.extent_width) != (m.viewport_width, m.extent_width) {
                    a.centrar_tira(false);
                }
            }
            Message::RolarTira(voltas, altura) => {
                let (de, ate) = (self.tamanho.1 - RODAPE - TIRA, self.tamanho.1 - RODAPE);
                let ha = self.dados.tira && self.editor.is_none() && !a.cheia;
                if !ha || !(de..ate).contains(&altura) {
                    return;
                }
                let ate = (a.tira.horizontal_offset - voltas * 3.0 * PASSO_DA_TIRA)
                    .clamp(0.0, (a.tira.extent_width - a.tira.viewport_width).max(0.0));
                a.tira.horizontal_offset = ate;
                _ = a.pelicula.request_scroll_to(ate, 0.0, true, |_| {});
            }
            Message::Mexeu => self.mostrar_controles(context),
            Message::Sobre(sim) => a.sobre = sim,
            Message::Rodou(voltas) => {
                if self.editor.is_none() && voltas != 0.0 {
                    self.passar(if voltas > 0.0 { -1 } else { 1 }, false, context);
                }
            }
            Message::Esconder => a.controles = !a.cheia,
            Message::Slide(id) => {
                if a.apresentando.is_some() && id == a.id {
                    // Uma foto que demora a abrir ganha mais tempo, em vez de ser pulada.
                    if a.ficha.is_some() || a.falha.is_some() {
                        self.passar(1, true, context);
                    } else {
                        self.marcar_slide(context);
                    }
                }
            }
            Message::Editavel(id, r) => self.editavel(id, r, context),
            Message::Previa(id, i, natural) => self.chegou_previa(id, i, natural, context),
            Message::Recortou => {
                self.recortou(context);
                // Os botões da barra de título mudam, e com eles o teclado sai da foto.
                self.focar();
            }
            Message::Riscou(p) => {
                self.riscou(p, context);
                if p.is_none() {
                    self.focar();
                }
            }
            _ => {}
        }
    }

    pub(super) fn agir_na_foto(&mut self, acao: Acao, context: &ComponentContext<Self>) {
        let Some(a) = &mut self.aberto else { return };
        match acao {
            Acao::Passar(n) => self.passar(n, false, context),
            Acao::IrPara(i) => {
                let i = i.min(a.lista.len() - 1);
                let n = i as i64 - a.atual as i64;
                self.passar(n, false, context);
            }
            Acao::Fechar => self.fechar_foto(context),
            Acao::Ampliar(f) => a.visor.tela().ampliar(f, None),
            Acao::Ajustar => a.visor.tela().ajustar(),
            Acao::Real => a.visor.tela().tamanho_real(),
            Acao::Girar => {
                let Some(f) = a.ficha else { return };
                a.orientacao = a.orientacao.girar(1);
                a.visor.tela().orientar(a.orientacao);
                let (p, o) = (a.caminho(), a.orientacao);
                if giro::guarda(f.tipo) {
                    self.giros.retain(|g| g.0 != p);
                    self.giros.push((p, f.tipo, o));
                    self.gravar_giros(context);
                } else if self.avisos.is_empty() {
                    let t = format!(
                        "Arquivos {} não guardam o giro. Para gravá-lo, use Editar e salve uma cópia.",
                        f.tipo.nome()
                    );
                    self.avisar(InfoBarSeverity::Informational, t);
                }
            }
            Acao::Favoritar => {
                let p = a.caminho();
                self.mudar_dados(|d| {
                    if !d.favoritos.remove(&p) {
                        d.favoritos.insert(p);
                    }
                });
            }
            Acao::Excluir => {
                let p = a.caminho();
                self.pedir_exclusao(vec![p], context);
            }
            Acao::Info => {
                a.info = !a.info;
                if a.info && a.detalhes.is_none() {
                    self.ler_detalhes(context);
                }
            }
            Acao::MudarData => {
                a.mudando_data = true;
                // O lápis some, e com ele iria o teclado.
                self.focar();
            }
            Acao::RodasDaData => {
                let Some(t) = a.momento() else { return };
                let (id, c) = (a.id, context.completion());
                _ = a.data.request_pick_date(DateTime::from_unix_secs(t), move |r| {
                    if let Ok(Some(d)) = r
                        && let Some(novo) = tempo::com_o_dia(t, d.ticks() / DateTime::TICKS_PER_SECOND)
                    {
                        _ = c.clone().complete(Message::NovaData(id, novo));
                    }
                });
            }
            Acao::RodasDaHora => {
                let Some(t) = a.momento() else { return };
                let (id, c, l) = (a.id, context.completion(), tempo::local(t));
                let minutos = i64::from(l.hora) * 60 + i64::from(l.minuto);
                let agora = TimeSpan {
                    duration: minutos * 60 * DateTime::TICKS_PER_SECOND,
                };
                _ = a.hora.request_pick_time(agora, move |r| {
                    if let Ok(Some(h)) = r {
                        let m = (h.duration / DateTime::TICKS_PER_SECOND / 60).clamp(0, 24 * 60 - 1) as u16;
                        let novo = tempo::Data {
                            hora: m / 60,
                            minuto: m % 60,
                            ..l
                        };
                        if let Some(novo) = tempo::do_local(novo) {
                            _ = c.clone().complete(Message::NovaData(id, novo));
                        }
                    }
                });
            }
            Acao::Cheia => {
                if a.cheia {
                    self.fechar_foto(context);
                } else {
                    a.cheia = true;
                    sistema::tela_cheia(self.janela, true);
                    self.mostrar_controles(context);
                }
            }
            Acao::Apresentar => {
                if a.apresentando.is_some() {
                    self.fechar_foto(context);
                    return;
                }
                a.cheia = true;
                a.controles = false;
                a.apresentando = Some(context.set_timeout(Duration::ZERO, Message::Nada));
                sistema::tela_cheia(self.janela, true);
                sistema::manter_acesa(true);
                self.marcar_slide(context);
            }
            Acao::Copiar => {
                let p = a.caminho();
                self.copiar(&[p]);
            }
            Acao::Mostrar => {
                let p = a.caminho();
                std::thread::spawn(move || sistema::mostrar_no_explorador(&p));
            }
            Acao::AbrirCom => {
                let (janela, p) = (self.janela, a.caminho());
                std::thread::spawn(move || sistema::abrir_com(janela, &p));
            }
            Acao::Imprimir => {
                let c = context.completion();
                let pedido = impressao::Pedido {
                    foto: a.caminho(),
                    orientacao: a.orientacao,
                    falhou: Box::new(move || {
                        let t = "A impressão falhou. Veja se a impressora está ligada.".into();
                        _ = c.clone().complete(Message::Avisar(InfoBarSeverity::Error, t));
                    }),
                };
                if let Err(e) = impressao::imprimir(self.janela, pedido) {
                    self.avisar(
                        InfoBarSeverity::Error,
                        format!("A impressão não abriu: {}.", e.message()),
                    );
                }
            }
            Acao::PapelDeParede | Acao::TelaDeBloqueio => {
                let (p, c) = (a.caminho(), context.completion());
                let (nome, definir): (_, Definir) = if acao == Acao::PapelDeParede {
                    ("O plano de fundo", sistema::papel_de_parede)
                } else {
                    ("A tela de bloqueio", sistema::tela_de_bloqueio)
                };
                std::thread::spawn(move || {
                    nucleo::decod::wic::iniciar_com();
                    _ = c.complete(match definir(&p) {
                        Ok(()) => Message::Avisar(InfoBarSeverity::Success, format!("{nome} agora é esta foto.")),
                        Err(e) => Message::Avisar(InfoBarSeverity::Error, format!("{nome} não mudou: {e}")),
                    });
                });
            }
            Acao::SalvarComo => self.salvar_como(None, context),
            Acao::Zoom(z) => a.visor.tela().ampliar(z / a.zoom, None),
            Acao::CopiarCaminho => {
                let p = a.caminho();
                if sistema::copiar_texto(self.janela, &p.to_string_lossy()) {
                    self.avisar(InfoBarSeverity::Success, "Caminho copiado.");
                }
            }
            Acao::Renomear => {
                let nome = a
                    .caminho()
                    .file_stem()
                    .unwrap_or_default()
                    .to_string_lossy()
                    .into_owned();
                self.pergunta = Some(Pergunta::Renomear(nome));
            }
            Acao::Redimensionar => {
                let Some(f) = a.ficha else { return };
                let natural = a.orientacao.tamanho(f.natural);
                self.pergunta = Some(Pergunta::Redimensionar(Redimensionar {
                    natural,
                    novo: natural,
                    bytes: f.bytes,
                    extensao: a
                        .caminho()
                        .extension()
                        .map_or(String::new(), |e| format!(".{}", e.to_string_lossy().to_lowercase())),
                    presa: true,
                    porcento: false,
                    formato: arquivo::FORMATOS.iter().position(|n| n.0 == f.tipo.nome()).unwrap_or(0),
                    qualidade: 80,
                    estimativa: None,
                }));
                self.pedir_estimativa(context);
            }
            outra => self.agir_na_edicao(outra, context),
        }
    }

    pub(super) fn renomear(&mut self, nome: &str, context: &ComponentContext<Self>) {
        let Some(a) = &mut self.aberto else { return };
        a.visor.parar_animacao();
        let p = a.caminho();
        match arquivo::renomear(&p, nome) {
            Ok(novo) if novo != p => {
                a.lista.trocar(a.atual, novo.clone());
                self.mostrar_atual(1, context);
                if self.dados.favoritos.contains(&p) {
                    self.mudar_dados(|d| {
                        d.favoritos.remove(&p);
                        d.favoritos.insert(novo);
                    });
                }
            }
            Ok(_) => {}
            Err(e) => self.avisar(InfoBarSeverity::Error, format!("A foto não foi renomeada: {e}")),
        }
    }

    /// Pergunta onde salvar e grava a foto como está no arquivo, com outro tamanho ou formato.
    pub(super) fn salvar_como(&self, r: Option<&Redimensionar>, context: &ComponentContext<Self>) {
        let Some((a, f)) = self.aberto.as_ref().and_then(|a| Some((a, a.ficha?))) else {
            return;
        };
        let (p, janela, c) = (a.caminho(), self.janela, context.completion());
        let base = p.file_stem().unwrap_or_default().to_string_lossy().into_owned();
        let mut tipos: Vec<(String, Vec<String>)> = arquivo::FORMATOS
            .iter()
            .map(|(n, e)| (n.to_string(), e.iter().map(|e| e.to_string()).collect()))
            .collect();
        let (sugestao, tamanho, qualidade) = match r {
            Some(r) => {
                tipos.swap(0, r.formato);
                let (l, h) = r.novo;
                let nome = format!("{base} ({l}x{h}).{}", tipos[0].1[0]);
                (nome, Some(r.novo), r.qualidade as f32 / 100.0)
            }
            None => {
                // No formato de agora é só uma cópia do arquivo, sem perder nada.
                let e = p.extension().unwrap_or_default().to_string_lossy().to_lowercase();
                match tipos.iter().position(|t| t.1.contains(&e)) {
                    Some(i) => tipos.swap(0, i),
                    None => tipos.insert(0, (f.tipo.nome().into(), vec![e.clone()])),
                }
                (format!("{base}.{e}"), None, 0.94)
            }
        };
        std::thread::spawn(move || {
            let sugestao = p.with_file_name(sugestao);
            if let Some(d) = sistema::escolher_destino(janela, &sugestao, &tipos) {
                let r = arquivo::exportar(&p, &d, tamanho, qualidade);
                _ = c.complete(Message::Exportou(r.map(|()| d)));
            }
        });
    }

    /// Giros e datas, um arquivo de cada vez; girar várias vezes seguidas grava só o resultado.
    fn gravar_giros(&mut self, context: &ComponentContext<Self>) {
        if self.girando || self.giros.is_empty() && self.datas.is_empty() {
            return;
        }
        self.girando = true;
        let c = context.completion();
        if self.giros.is_empty() {
            let (id, p, t) = self.datas.remove(0);
            std::thread::spawn(move || _ = c.complete(Message::DataGravada(id, propriedades::gravar_data(&p, t))));
            return;
        }
        let (p, tipo, o) = self.giros.remove(0);
        std::thread::spawn(move || _ = c.complete(Message::GiroGravado(giro::gravar(&p, tipo, o))));
    }

    pub(super) fn ver_foto(&self, a: &Aberto, context: &mut ViewContext<Self>) -> Grid {
        let e = context.sender();
        let c = cores(self.esquema);
        let mut partes = vec![keyed("foto", self.palco(a, context, &c))];
        if !a.cheia {
            match &self.editor {
                Some(ed) => {
                    if ed.tinta.is_none() {
                        partes.push(keyed("painel", self.painel_da_edicao(ed, &e, &c).grid_column(1)));
                    }
                    partes.push(keyed(
                        "rodape-e",
                        self.rodape_da_edicao(a, &e, &c).grid_row(2).grid_column_span(2),
                    ));
                }
                None => {
                    if self.dados.tira {
                        partes.push(keyed("tira", self.tira(a, context, &c).grid_row(1)));
                    }
                    partes.push(keyed("rodape", self.rodape(a, &e, &c).grid_row(2).grid_column_span(2)));
                    if a.info {
                        let i = informacoes(a, self.dados.favoritos.contains(&a.caminho()), &e, &c);
                        partes.push(keyed("painel-i", i.grid_column(1).grid_row_span(2)));
                    }
                }
            }
        }
        Grid::new()
            .background(c.fundo)
            .rows([GridLength::STAR, GridLength::Auto, GridLength::Auto])
            .columns([GridLength::STAR, GridLength::Auto])
            .keyed_children(partes)
    }

    /// A imagem e o que flutua sobre ela.
    fn palco(&self, a: &Aberto, context: &mut ViewContext<Self>, c: &Cores) -> Border {
        let e = context.sender();
        if let Some(corrente) = &a.corrente {
            let (corrente, painel, foco, envio) = (corrente.0.clone(), a.painel.clone(), a.foco.clone(), e.clone());
            context.use_effect_guard("superficie", a.superficie, move || {
                _ = painel.request_set_swap_chain(corrente, |_| {});
                _ = foco.request_focus();
                painel.observe_surface_metrics(move |m| {
                    if let SwapChainPanelEvent::Metrics {
                        width,
                        height,
                        scale_x,
                        scale_y,
                        ..
                    } = m
                    {
                        let px = |d: f64, e: f32| (d * f64::from(e)).round() as u32;
                        _ = envio.send(Message::Medida(
                            (px(width, scale_x), px(height, scale_y)),
                            (scale_x, scale_y),
                        ));
                    }
                })
            });
        }
        let t = |a: &Aberto| Rc::clone(&a.toque);
        let (t1, t2, t3, t4, t5, t6) = (t(a), t(a), t(a), t(a), t(a), t(a));
        let (e1, e2, e3) = (e.clone(), e.clone(), e.clone());
        let (cheia, visiveis, foco) = (a.cheia, a.controles, a.foco.clone());
        let toque = Border::new()
            // Quase transparente: sem cor nenhuma, o mouse passaria direto.
            .background(Color::argb(1, 0, 0, 0))
            .capture_pointer_on_press(true)
            .on_pointer_pressed(move |p: PointerEventInfo| {
                // Sem isto, o teclado fica com o último botão usado.
                _ = foco.request_focus();
                if let Some(ponto) = t1.apertou(&p) {
                    _ = e1.send(Message::Riscou(Some(ponto)));
                }
            })
            .on_pointer_moved(move |p: PointerEventInfo| {
                let parado = t2.ponteiro.get() == Some(t2.px(&p));
                if let Some(ponto) = t2.moveu(&p) {
                    _ = e2.send(Message::Riscou(Some(ponto)));
                }
                // O Windows repete o movimento com o mouse parado quando algo muda embaixo dele.
                if cheia && !visiveis && !parado {
                    _ = e2.send(Message::Mexeu);
                }
            })
            .on_pointer_exited(move |_: PointerEventInfo| t3.ponteiro.set(None))
            .on_pointer_released(move |_: PointerEventInfo| {
                _ = e3.send(t4.soltou());
            })
            .on_pointer_capture_lost(e.callback(move |()| t5.soltou()))
            .on_double_tapped(e.callback(move |()| {
                if t6.recorte.borrow().is_none() && t6.riscando.get().is_none() {
                    t6.visor.tela().alternar(t6.ponteiro.get());
                }
                Message::Nada
            }));
        // Na edição, o botão direito não faz nada.
        let toque: View = if self.editor.is_none() && a.ficha.is_some() {
            toque.command_bar_flyout(menu_do_botao_direito(&e, self.dados.tira))
        } else {
            toque.into()
        };
        let mut camadas = vec![
            keyed("superficie", SwapChainPanel::new().element_ref(&a.painel)),
            keyed("toque", toque),
            // Recebe o teclado, sem aparecer.
            keyed(
                "foco",
                Button::new()
                    .element_ref(&a.foco)
                    .width(1.0)
                    .height(1.0)
                    .opacity(0.0)
                    .is_hit_test_visible(false)
                    .automation_name(a.nome())
                    .horizontal_alignment(HorizontalAlignment::Left)
                    .vertical_alignment(VerticalAlignment::Top),
            ),
        ];
        if let Some(f) = &a.falha {
            camadas.push(keyed("falha", vazio(glifo::QUEBRADA, "Esta foto não abriu", f, None)));
        }
        if self.editor.is_none() && a.controles {
            let seta = |g: &str, nome: &str, n: i64, lado| {
                Border::new()
                    .margin(8.0)
                    .corner_radius(4.0)
                    .background(c.flutua)
                    .horizontal_alignment(lado)
                    .vertical_alignment(VerticalAlignment::Center)
                    .content(
                        Button::new()
                            .style(ButtonStyle::Subtle)
                            .width(20.0)
                            .height(48.0)
                            .padding(0.0)
                            .automation_name(nome)
                            .on_click(ao(&e, Acao::Passar(n)))
                            .content(icone(g, 12.0))
                            .tooltip(nome),
                    )
            };
            if a.sobre && a.atual > 0 {
                let s = seta(glifo::ESQUERDA, "Anterior", -1, HorizontalAlignment::Left);
                camadas.push(keyed("anterior", s));
            }
            if a.sobre && a.atual + 1 < a.lista.len() {
                let s = seta(glifo::DIREITA, "Próximo", 1, HorizontalAlignment::Right);
                camadas.push(keyed("proxima", s));
            }
            if a.cheia {
                camadas.push(keyed(
                    "sair",
                    Border::new()
                        .margin(12.0)
                        .corner_radius(CANTO)
                        .background(c.flutua)
                        .horizontal_alignment(HorizontalAlignment::Right)
                        .vertical_alignment(VerticalAlignment::Top)
                        .content(botao_icone(
                            glifo::FECHAR,
                            "Sair da tela cheia (Esc)",
                            ao(&e, Acao::Fechar),
                        )),
                ));
            }
        }
        let margem = if self.editor.is_some() && !a.cheia {
            Thickness::new(16.0, 8.0, 16.0, 17.0)
        } else {
            Thickness::uniform(0.0)
        };
        Border::new()
            .background(c.fundo)
            // Da área toda, para as setas não sumirem quando o mouse passa para elas.
            .on_pointer_entered(e.callback(|_: PointerEventInfo| Message::Sobre(true)))
            .on_pointer_exited(e.callback(|_: PointerEventInfo| Message::Sobre(false)))
            .content(Grid::new().margin(margem).keyed_children(camadas))
    }

    /// À esquerda da barra de título.
    pub(super) fn ferramentas(&self, a: &Aberto, e: &Enviar) -> Vec<KeyedView> {
        let aberta = a.ficha.is_some();
        let b = |chave: &'static str, g: &str, nome: &str, pode: bool, acao: Acao| {
            keyed(
                chave,
                botao_cru(g, nome).is_enabled(pode).on_click(ao(e, acao)).tooltip(nome),
            )
        };
        vec![
            keyed(
                "editar",
                Button::new()
                    .is_enabled(aberta)
                    .width(84.0)
                    .height(36.0)
                    .padding(0.0)
                    .margin(Thickness::new(0.0, 0.0, 8.0, 0.0))
                    .automation_name("Editar")
                    .on_click(ao(e, Acao::Editar))
                    .content(rotulado(glifo::EDITAR_FOTO, "Editar").margin(Thickness::new(0.0, 0.0, 0.0, 2.0)))
                    .tooltip("Editar (Ctrl+E)"),
            ),
            b("girar", glifo::GIRAR, "Girar (Ctrl+R)", aberta, Acao::Girar),
            b("excluir", glifo::APAGAR, "Excluir (Del)", true, Acao::Excluir),
            b("imprimir", glifo::IMPRIMIR, "Imprimir (Ctrl+P)", aberta, Acao::Imprimir),
            keyed(
                "mais",
                botao_cru(glifo::MAIS, "Ver mais").command_bar_flyout(self.menu_da_foto(a, e)),
            ),
        ]
    }

    /// O "…".
    fn menu_da_foto(&self, a: &Aberto, e: &Enviar) -> CommandBarFlyout {
        let favorita = self.dados.favoritos.contains(&a.caminho());
        let (coracao, favorita) = if favorita {
            (glifo::CORACAO_CHEIO, "Tirar dos favoritos")
        } else {
            (glifo::CORACAO, "Adicionar aos favoritos")
        };
        let item = comando;
        let mut v = vec![
            item("salvar", glifo::SALVAR, "Salvar como", "Ctrl+S"),
            item("copiar", glifo::COPIAR, "Copiar", "Ctrl+C"),
            item("caminho", glifo::CAMINHO, "Copiar como caminho", "Ctrl+Shift+C"),
            CommandBarCommand::separator("l1"),
            item("redimensionar", glifo::REDIMENSIONAR, "Redimensionar imagem", ""),
            item("definir", glifo::DEFINIR, "Definir como", "").submenu(definir_como()),
            CommandBarCommand::separator("l2"),
            item("favorita", coracao, favorita, "Ctrl+D"),
            item("outra", glifo::ABRIR, "Abrir outra foto", "Ctrl+O"),
        ];
        // Pela galeria, o botão de voltar já leva até ela.
        if !self.galeria_pedida {
            v.push(item("galeria", glifo::FOTOS, "Abrir a galeria", ""));
        }
        v.push(CommandBarCommand::separator("l3"));
        v.push(item("configurar", glifo::AJUSTES, "Configurações", ""));
        CommandBarFlyout::new([], v, e.callback(escolhida)).placement(FlyoutPlacement::BottomEdgeAlignedLeft)
    }

    fn rodape(&self, a: &Aberto, e: &Enviar, c: &Cores) -> Border {
        let botao = |g: &str, nome: &str, acao: Acao| {
            Border::new().content(botao_cru(g, nome).height(28.0).on_click(ao(e, acao)).tooltip(nome))
        };
        let tira = self.dados.tira;
        let nome = if tira {
            "Ocultar Película fotográfica (F)"
        } else {
            "Mostrar Película fotográfica (F)"
        };
        let mut esquerda = vec![
            keyed(
                "tira",
                botao(
                    if tira { glifo::PELICULA_CHEIA } else { glifo::PELICULA },
                    nome,
                    Acao::Pelicula,
                ),
            ),
            keyed(
                "slides",
                botao(
                    glifo::APRESENTAR,
                    "Iniciar apresentação de slides (F5)",
                    Acao::Apresentar,
                )
                .margin(Thickness::new(0.0, 0.0, 12.0, 0.0)),
            ),
        ];
        if let Some(f) = &a.ficha {
            let (l, h) = a.orientacao.tamanho(f.natural);
            esquerda.extend(medidas(f, (f64::from(l), f64::from(h)), true, c));
        }
        barra(c).content(
            Grid::new()
                .columns([GridLength::STAR, GridLength::Auto, GridLength::STAR])
                .children((
                    StackPanel::new()
                        .orientation(Orientation::Horizontal)
                        .margin(Thickness::new(8.0, 0.0, 0.0, 0.0))
                        .keyed_children(esquerda),
                    botao(
                        if a.info { glifo::INFO_CHEIO } else { glifo::INFO },
                        "Informações do arquivo (I)",
                        Acao::Info,
                    )
                    .grid_column(1)
                    .vertical_alignment(VerticalAlignment::Center),
                    rodape_do_zoom(a, e, c, true, true)
                        .grid_column(2)
                        .horizontal_alignment(HorizontalAlignment::Right),
                )),
        )
    }

    /// Só existem as miniaturas à vista, mais uma tela para cada lado: a pasta pode ter milhares.
    fn tira(&self, a: &Aberto, context: &mut ViewContext<Self>, c: &Cores) -> ScrollView {
        let e = &context.sender();
        let (pelicula, envio) = (a.pelicula.clone(), e.clone());
        context.use_effect_guard("tira", (), move || {
            let ultima = Cell::new(None);
            pelicula.observe_view(move |m| {
                // Rolar só importa a cada poucas fotos.
                let lugar = (
                    (m.horizontal_offset / (4.0 * PASSO_DA_TIRA)) as i64,
                    m.viewport_width as i64,
                    m.extent_width as i64,
                );
                if ultima.replace(Some(lugar)) != Some(lugar) {
                    _ = envio.send(Message::Tira(m));
                }
            })
        });
        let total = a.lista.len();
        let cabem = (self.tamanho.0 / PASSO_DA_TIRA) as usize + 1;
        let de = (a.tira.horizontal_offset / PASSO_DA_TIRA) as usize;
        let perto = de.saturating_sub(cabem)..(de + 2 * cabem).min(total);
        let fotos = (0..total).skip(perto.start).take(perto.len()).map(|i| {
            let caminho = a.lista.caminho(i);
            let modificada = match &a.lista {
                Lista::Acervo(ac, v) => ac.itens[v[i] as usize].modificada,
                Lista::Caminhos(_) => 0,
            };
            let chave = Chave {
                caminho: caminho.clone(),
                modificada,
                lado: lado(QUADRO.0, self.escala),
            };
            let nome = caminho.file_name().unwrap_or_default().to_string_lossy().into_owned();
            let atual = i == a.atual;
            keyed(
                caminho.to_string_lossy().into_owned(),
                Button::new()
                    .style(ButtonStyle::Subtle)
                    .width(QUADRO.0)
                    .height(QUADRO.1)
                    .padding(0.0)
                    .horizontal_content_alignment(HorizontalAlignment::Stretch)
                    .vertical_content_alignment(VerticalAlignment::Stretch)
                    .automation_name(nome)
                    .margin(Thickness::new(PASSO_DA_TIRA * i as f64, 0.0, 0.0, 0.0))
                    .horizontal_alignment(HorizontalAlignment::Left)
                    .on_click(ao(e, Acao::IrPara(i)))
                    .content(
                        Border::new()
                            // Cobre a borda do próprio botão.
                            .margin(-1.0)
                            .corner_radius(4.0)
                            .background(c.marcado)
                            .border_brush(ThemeBrush::Accent)
                            .border_thickness(if atual { 2.0 } else { 0.0 })
                            .content(Grid::new().keyed_children([miniatura(chave, true)])),
                    ),
            )
        });
        ScrollView::new()
            .element_ref(&a.pelicula)
            .height(TIRA)
            .content_orientation(ScrollingContentOrientation::Horizontal)
            .vertical_scroll_bar_visibility(ScrollingScrollBarVisibility::Hidden)
            .content(
                Grid::new()
                    .width(PASSO_DA_TIRA * total as f64 - VAO)
                    .margin(Thickness::new(MARGEM_DA_TIRA, 6.0, MARGEM_DA_TIRA, 0.0))
                    .horizontal_alignment(HorizontalAlignment::Center)
                    .vertical_alignment(VerticalAlignment::Top)
                    .keyed_children(fotos),
            )
    }

    /// Uma cópia nova entra ao lado da original e passa a ser a foto aberta.
    pub(super) fn mostrar_copia(&mut self, p: &Path, context: &ComponentContext<Self>) {
        if let Some(a) = &mut self.aberto {
            a.lista.por(a.atual + 1, p.to_path_buf());
            a.atual += 1;
        }
        self.mostrar_atual(1, context);
    }
}

/// Usa a foto no plano de fundo ou na tela de bloqueio.
type Definir = fn(&Path) -> Result<(), String>;

/// O que cada item dos menus faz.
const MENU: [(&str, Acao); 16] = [
    ("salvar", Acao::SalvarComo),
    ("copiar", Acao::Copiar),
    ("caminho", Acao::CopiarCaminho),
    ("redimensionar", Acao::Redimensionar),
    ("bloqueio", Acao::TelaDeBloqueio),
    ("fundo", Acao::PapelDeParede),
    ("favorita", Acao::Favoritar),
    ("outra", Acao::EscolherArquivo),
    ("galeria", Acao::Galeria),
    ("configurar", Acao::Configurar(true)),
    ("explorador", Acao::Mostrar),
    ("programa", Acao::AbrirCom),
    ("editar", Acao::Editar),
    ("excluir", Acao::Excluir),
    ("tira", Acao::Pelicula),
    ("slides", Acao::Apresentar),
];

fn escolhida(k: Key) -> Message {
    let a = MENU.iter().find(|a| Key::from(a.0) == k);
    a.map_or(Message::Nada, |a| Message::Acao(a.1.clone()))
}

fn item(chave: &'static str, g: &str, nome: &str, atalho: &str) -> MenuItem {
    let i = MenuItem::item(chave, nome).icon(no_menu(g));
    if atalho.is_empty() { i } else { i.shortcut(atalho) }
}

/// O mesmo que `item`, nos menus de um nível só acima.
fn comando(chave: &'static str, g: &str, nome: &str, atalho: &str) -> CommandBarCommand {
    let b = CommandBarCommand::button_with_icon(chave, nome, no_menu(g));
    if atalho.is_empty() { b } else { b.shortcut(atalho) }
}

fn definir_como() -> [MenuItem; 2] {
    [
        item("bloqueio", glifo::BLOQUEIO, "Tela de bloqueio", "Ctrl+L"),
        item("fundo", glifo::MONITOR, "Plano de fundo", "Ctrl+B"),
    ]
}

fn abrir_com() -> [MenuItem; 3] {
    [
        MenuItem::item("explorador", "Explorador de Arquivos")
            .detail("Abrir a pasta recipiente")
            .icon(sistema::icone_do_explorador().unwrap_or_else(|| no_menu(glifo::PASTA))),
        MenuItem::separator("l"),
        item("programa", glifo::SOMAR, "Escolher outro aplicativo", ""),
    ]
}

/// À direita da barra de título.
pub fn botao_abrir_com(e: &Enviar) -> View {
    DropDownButton::new()
        .content("Abrir com")
        .menu(Menu::new(abrir_com(), e.callback(escolhida)).placement(FlyoutPlacement::BottomEdgeAlignedRight))
}

fn menu_do_botao_direito(e: &Enviar, tira: bool) -> CommandBarFlyout {
    let b = |chave, g, nome| comando(chave, g, nome, "");
    let tira = if tira {
        "Ocultar Película fotográfica"
    } else {
        "Mostrar Película fotográfica"
    };
    CommandBarFlyout::new(
        [
            b("copiar", glifo::COPIAR, "Copiar"),
            b("editar", glifo::EDITAR_FOTO, "Editar"),
            b("excluir", glifo::APAGAR, "Excluir"),
        ],
        [
            b("salvar", glifo::SALVAR_COMO, "Salvar como").shortcut("Ctrl+S"),
            b("com", glifo::ABRIR_COM, "Abrir com").submenu(abrir_com()),
            b("caminho", glifo::CAMINHO, "Copiar como caminho").shortcut("Ctrl+Shift+C"),
            CommandBarCommand::separator("l1"),
            b("redimensionar", glifo::REDIMENSIONAR, "Redimensionar imagem"),
            b("definir", glifo::DEFINIR, "Definir como").submenu(definir_como()),
            CommandBarCommand::separator("l2"),
            b("tira", glifo::GRADE, tira).shortcut("F"),
            b("slides", glifo::APRESENTAR, "Iniciar apresentação de slides").shortcut("F5"),
        ],
        e.callback(escolhida),
    )
    .placement(FlyoutPlacement::BottomEdgeAlignedLeft)
    .always_expanded(112.0)
}

/// A faixa de baixo.
pub fn barra(c: &Cores) -> Border {
    Border::new().height(RODAPE).background(c.barra)
}

/// Formato, dimensões e, no visualizador, o tamanho do arquivo.
pub fn medidas(f: &Ficha, (l, h): (f64, f64), com_bytes: bool, c: &Cores) -> Vec<KeyedView> {
    let com_icone = |g: &str, t: String| {
        StackPanel::new()
            .orientation(Orientation::Horizontal)
            .spacing(7.0)
            .children((desenho(g, 12.0), texto(t, LEGENDA)))
    };
    let linha = || divisoria(c, 12.0).margin(Thickness::new(8.0, 0.0, 8.0, 0.0));
    let mut v = vec![
        keyed("tipo", texto(f.tipo.nome(), LEGENDA)),
        keyed("d1", linha()),
        keyed("tamanho", com_icone(glifo::DIMENSOES, format!("{l:.0} x {h:.0}"))),
    ];
    if com_bytes {
        v.push(keyed("d2", linha()));
        v.push(keyed("bytes", com_icone(glifo::SALVAR, tamanho(f.bytes))));
    }
    v
}

/// Zoom em porcentagem, botões e a barra deslizante.
pub fn rodape_do_zoom(a: &Aberto, e: &Enviar, c: &Cores, visor: bool, ligado: bool) -> StackPanel {
    const FIXOS: [f64; 12] = [8.0, 7.0, 6.0, 5.0, 4.0, 3.0, 2.0, 1.0, 0.75, 0.5, 0.25, 0.1];
    let porcento = format!("{:.0}%", a.zoom * 100.0);
    // A barra anda em passos iguais para os olhos: cada pedaço multiplica o zoom pelo mesmo tanto.
    let menor = a.visor.tela().vista().map_or(0.1, |v| v.zoom_ajustado()).min(1.0);
    let faixa = (ZOOM_MAIOR / menor).ln();
    let lugar = ((a.zoom / menor).ln() / faixa * 100.0).clamp(0.0, 100.0);
    let itens = FIXOS.iter().enumerate();
    let itens = itens.map(|(i, z)| MenuItem::item(i, format!("{:.0}%", z * 100.0)));
    let b = |g: &str, nome: &str, pode: bool, acao: Acao| {
        botao_cru(g, nome)
            .height(28.0)
            .is_enabled(ligado && pode)
            .on_click(ao(e, acao))
            .tooltip(nome)
    };
    let folga = |n: f64| Thickness::new(n, 0.0, n, 0.0);
    let mut v = vec![
        keyed(
            "real",
            if a.ajustada {
                b(glifo::TAMANHO_REAL, "Zoom no tamanho real (Ctrl+1)", true, Acao::Real)
            } else {
                b(glifo::AJUSTAR, "Ajustar à janela (Ctrl+0)", true, Acao::Ajustar)
            },
        ),
        keyed(
            "porcento",
            DropDownButton::new()
                .width(80.0)
                .height(24.0)
                .margin(folga(8.0))
                .vertical_alignment(VerticalAlignment::Center)
                .is_enabled(ligado)
                .automation_name(format!("Zoom em {porcento}"))
                .content(texto(porcento, LEGENDA))
                .menu(Menu::new(
                    itens,
                    e.callback(|k: Key| {
                        let i = (0..FIXOS.len()).find(|&i| Key::from(i) == k);
                        i.map_or(Message::Nada, |i| Message::Acao(Acao::Zoom(FIXOS[i])))
                    }),
                )),
        ),
        keyed(
            "menos",
            b(
                glifo::AFASTAR,
                "Reduzir (-)",
                visor || !a.ajustada,
                Acao::Ampliar(1.0 / PASSO),
            ),
        ),
        keyed(
            "barra",
            Slider::new()
                .width(if visor { 100.0 } else { 153.0 })
                .margin(folga(if visor { 19.0 } else { 8.0 }))
                .minimum(0.0)
                .maximum(100.0)
                .step_frequency(1.0)
                .value(lugar)
                .is_enabled(ligado)
                .automation_name("Zoom")
                .on_value_changed(e.callback(move |v: f64| {
                    // O app também move a barra; só vale o que veio do usuário.
                    if (v - lugar).abs() < 0.75 {
                        Message::Nada
                    } else {
                        Message::Acao(Acao::Zoom(menor * (v / 100.0 * faixa).exp()))
                    }
                })),
        ),
        keyed("mais", b(glifo::APROXIMAR, "Ampliar (+)", true, Acao::Ampliar(PASSO))),
    ];
    if visor {
        v.push(keyed(
            "linha",
            divisoria(c, 24.0).margin(Thickness::new(10.0, 0.0, 4.0, 0.0)),
        ));
        v.push(keyed("cheia", b(glifo::CHEIA, "Tela inteira (F11)", true, Acao::Cheia)));
    }
    StackPanel::new()
        .orientation(Orientation::Horizontal)
        .margin(Thickness::new(0.0, 0.0, if visor { 8.0 } else { 2.0 }, 0.0))
        .vertical_alignment(VerticalAlignment::Center)
        .keyed_children(v)
}

const PAINEL_INFO: f64 = 336.0;

fn informacoes(a: &Aberto, favorita: bool, e: &Enviar, c: &Cores) -> Border {
    let caminho = a.caminho();
    let mut campos: Vec<(&'static str, String)> = Vec::new();
    if let Some(f) = &a.ficha {
        let (l, h) = a.orientacao.tamanho(f.natural);
        let mut t = format!("{l} x {h}\n{}", tamanho(f.bytes));
        if let Some((d, _)) = &a.detalhes {
            if let Some(n) = d.dpi {
                t += &format!("   {n} dpi");
            }
            if let Some(n) = d.bits {
                t += &format!("   {n} bit");
            }
        }
        campos.push(("Informações de tamanho", t));
    }
    campos.push((
        "Origem e local da pasta",
        format!("Este Computador\n{}", caminho.display()),
    ));
    // Uma linha por texto: o passo entre elas é maior que o de um texto quebrado, como no Fotos.
    let campo = |nome: &str, valor: String| {
        let passo = if valor.contains(" x ") || valor.contains(':') && valor.contains('\\') {
            6.0
        } else {
            4.0
        };
        let mut v = vec![keyed("nome", texto(nome, CORPO).font_weight(FontWeight::SEMI_BOLD))];
        v.extend(
            valor
                .lines()
                .enumerate()
                .map(|(i, t)| keyed(i, texto(t, CORPO).foreground(c.fraco).text_wrapping(TextWrapping::Wrap))),
        );
        StackPanel::new().spacing(passo).keyed_children(v)
    };
    let atalho = |lugar: (i32, i32), g: &str, nome: &str, acao: Acao| {
        Button::new()
            .style(ButtonStyle::Subtle)
            .grid_row(lugar.0)
            .grid_column(lugar.1)
            .height(64.0)
            .padding(0.0)
            .horizontal_alignment(HorizontalAlignment::Stretch)
            .automation_name(nome)
            .on_click(ao(e, acao))
            .content(StackPanel::new().spacing(7.0).children((
                desenho(g, 16.0),
                texto(nome, LEGENDA).horizontal_alignment(HorizontalAlignment::Center),
            )))
    };
    let (coracao, favorita) = if favorita {
        (glifo::CORACAO_CHEIO, "Tirar dos favoritos")
    } else {
        (glifo::CORACAO, "Favoritar")
    };
    let mut v: Vec<KeyedView> = vec![
        keyed(
            "atalhos",
            Grid::new()
                .margin(Thickness::new(-4.0, 0.0, -4.0, 0.0))
                .columns([GridLength::STAR; 2])
                .rows([GridLength::Auto; 2])
                .children((
                    atalho(
                        (0, 0),
                        glifo::REDIMENSIONAR,
                        "Redimensionar Imagem",
                        Acao::Redimensionar,
                    ),
                    atalho((0, 1), glifo::CAMINHO, "Copiar como caminho", Acao::CopiarCaminho),
                    atalho((1, 0), coracao, favorita, Acao::Favoritar),
                    atalho((1, 1), glifo::ABRIR_LOCAL, "Abrir Local", Acao::Mostrar),
                )),
        ),
        keyed(
            "linha",
            Border::new()
                .height(1.0)
                .background(c.divisa)
                .margin(Thickness::new(0.0, -20.0, 0.0, -6.0)),
        ),
        keyed(
            "nome",
            Grid::new().columns([GridLength::STAR, GridLength::Auto]).children((
                campo("Nome do arquivo", a.nome()),
                Border::new().grid_column(1).content(botao_icone(
                    glifo::EDITAR,
                    "Renomear (F2)",
                    ao(e, Acao::Renomear),
                )),
            )),
        ),
    ];
    if let Some(t) = a.momento() {
        let quando = tempo::local(t).completa();
        let muda = a.ficha.is_some_and(|f| propriedades::guarda_data(f.tipo));
        let view = if a.mudando_data && muda {
            let (dia, hora) = quando.split_once('\n').unwrap_or_default();
            let elo = |t: &str, nome: &str, onde: &ElementRef<Button>, acao: Acao| {
                Button::new()
                    .style(ButtonStyle::TextLink)
                    .horizontal_alignment(HorizontalAlignment::Left)
                    .element_ref(onde)
                    .padding(1.0)
                    .automation_name(format!("{nome}: {t}"))
                    .on_click(ao(e, acao))
                    .content(texto(t, CORPO).foreground(c.fraco))
            };
            StackPanel::new()
                .children((
                    texto("Data e hora", CORPO)
                        .font_weight(FontWeight::SEMI_BOLD)
                        .margin(Thickness::new(0.0, 0.0, 0.0, 2.0)),
                    elo(dia, "Mudar a data", &a.data, Acao::RodasDaData),
                    elo(hora, "Mudar a hora", &a.hora, Acao::RodasDaHora),
                ))
                .into()
        } else {
            let mut v = vec![keyed("campo", campo("Data e hora", quando))];
            // Como no Fotos, sem o lápis onde a data não pode ser guardada.
            if muda {
                v.push(keyed(
                    "lapis",
                    Border::new()
                        .grid_column(1)
                        .vertical_alignment(VerticalAlignment::Center)
                        .content(botao_icone(glifo::EDITAR, "Editar data e hora", ao(e, Acao::MudarData))),
                ));
            }
            View::from(
                Grid::new()
                    .columns([GridLength::STAR, GridLength::Auto])
                    .keyed_children(v),
            )
        };
        v.push(keyed("data", view));
    }
    let linhas = |v: Vec<(&'static str, String)>| v.into_iter().map(|(nome, valor)| keyed(nome, campo(nome, valor)));
    v.extend(linhas(campos));
    if let Some((d, h)) = &a.detalhes {
        if let Some(h) = h {
            v.push(keyed(
                "histograma",
                StackPanel::new().spacing(8.0).children((
                    texto("Histograma de cores", CORPO).font_weight(FontWeight::SEMI_BOLD),
                    Border::new()
                        .corner_radius(4.0)
                        .background(c.grupo)
                        .height(140.0)
                        .content(
                            Image::new()
                                .source_data(EncodedImage::new(Arc::clone(h)))
                                .stretch(Stretch::Fill),
                        ),
                )),
            ));
        }
        v.extend(linhas(d.camera.clone()));
    }
    Border::new()
        .width(PAINEL_INFO)
        .margin(13.0)
        .corner_radius(CANTO)
        .background(c.barra)
        .content(
            Grid::new().rows([GridLength::Auto, GridLength::STAR]).children((
                Border::new()
                    .height(48.0)
                    .background(c.grupo)
                    .corner_radius(CornerRadius::new(CANTO, CANTO, 0.0, 0.0))
                    .content(
                        Grid::new()
                            .columns([GridLength::STAR, GridLength::Auto])
                            .margin(Thickness::new(21.0, 0.0, 5.0, 0.0))
                            .children((
                                texto("Informação", 18.0)
                                    .font_weight(FontWeight::SEMI_BOLD)
                                    .automation_heading_level(AutomationHeadingLevel::Level2),
                                Border::new()
                                    .grid_column(1)
                                    .vertical_alignment(VerticalAlignment::Center)
                                    .content(botao_icone(glifo::FECHAR, "Fechar", ao(e, Acao::Info))),
                            )),
                    ),
                rolagem(
                    StackPanel::new()
                        .spacing(18.0)
                        .margin(Thickness::new(22.0, 4.0, 22.0, 20.0))
                        .keyed_children(v),
                )
                .grid_row(1),
            )),
        )
}

/// Como o arquivo está agora: nos formatos que guardam o giro, com os que foram feitos aqui.
pub trait Gravada {
    fn orientacao_gravada(&self, a: &Aberto) -> Orientacao;
}

impl Gravada for Ficha {
    fn orientacao_gravada(&self, a: &Aberto) -> Orientacao {
        if giro::guarda(self.tipo) {
            a.orientacao
        } else {
            self.orientacao
        }
    }
}
