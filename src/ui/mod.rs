//! A janela: guarda o estado, recebe as ações e escolhe o que mostrar.

mod ajustes;
mod editor;
mod galeria;
mod tema;
mod tracado;
mod visualizador;

use crate::sistema;
use editor::{Aba, Editor, Ferramenta, PONTAS, Ponta};
use nucleo::acervo::Acervo;
use nucleo::arquivo::{self, FORMATOS, MAIOR};
use nucleo::atualizacao::Estado;
use nucleo::dados::{Dados, Tema};
use nucleo::decod::{Imagem, Orientacao, Tipo};
use nucleo::edicao::Destino;
use nucleo::grade::{self, Linha};
use nucleo::miniaturas::{self, Bytes};
use nucleo::propriedades::Detalhes;
use nucleo::vigia::{self, Vigia};
use nucleo::visor::Evento;
use std::cell::RefCell;
use std::collections::HashSet;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::time::Duration;
use tema::*;
use visualizador::{Aberto, Lista};
use windows_reactor::*;

const TAMANHO: (f64, f64) = (1240.0, 820.0);
const MINIMO: (f64, f64) = (760.0, 540.0);
/// Quanto fica na tela um aviso que não é de erro.
const AVISO: Duration = Duration::from_secs(5);
/// Espera a digitação parar antes de procurar.
const DIGITACAO: Duration = Duration::from_millis(150);
/// O mesmo antes de calcular quanto a foto redimensionada vai ocupar.
const CONTA: Duration = Duration::from_millis(350);

pub fn abrir() -> windows_core::Result<()> {
    App::run_component::<Janela>(())
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Pagina {
    Galeria,
    Favoritos,
    Pastas,
    Pasta(PathBuf),
}

#[derive(Clone, Debug, PartialEq)]
pub enum Acao {
    Ir(Pagina),
    Voltar,
    FecharAviso,
    EscolherArquivo,
    EscolherPasta,
    /// Na lista de fotos à vista; o segundo valor diz se é para marcar em vez de abrir.
    Tocar(u32, bool),
    Selecionar(bool),
    MarcarTudo,
    MarcarGrupo(u32, u32),
    FavoritarMarcadas,
    CopiarMarcadas,
    ExcluirMarcadas,
    Tamanho(u8),
    Quadradas(bool),
    TirarPasta(PathBuf),
    Tema(Tema),
    ConfirmarExclusao(bool),
    AtualizarSozinho(bool),
    /// O botão da atualização, que procura, baixa ou abre a página.
    Atualizar,
    Apresentacao(u8),
    RodaPassa(bool),
    Encher(bool),
    Registrar,
    /// Abre ou fecha as configurações, que cobrem o que estiver aberto.
    Configurar(bool),
    /// Da foto aberta pelo Explorador para a galeria.
    Galeria,
    // Na foto aberta.
    Passar(i64),
    IrPara(usize),
    Fechar,
    Ampliar(f64),
    Ajustar,
    Real,
    Girar,
    Favoritar,
    Excluir,
    Info,
    Cheia,
    Apresentar,
    Copiar,
    Mostrar,
    AbrirCom,
    Imprimir,
    PapelDeParede,
    TelaDeBloqueio,
    SalvarComo,
    CopiarCaminho,
    Renomear,
    Redimensionar,
    Pelicula,
    /// Troca a data por dois botões, e depois abre as rodas da data ou as da hora.
    MudarData,
    RodasDaData,
    RodasDaHora,
    /// Zoom escolhido, em vezes o tamanho real.
    Zoom(f64),
    /// Um item da galeria, pelo menu do botão direito.
    NaGaleria(u32, NaGaleria),
    // Na edição.
    Editar,
    Aba(Aba),
    Filtro(usize),
    MaisFiltros,
    /// O número do controle e o valor.
    Ajuste(usize, f32),
    /// Um grupo de controles foi aberto ou fechado.
    Abrir(usize, bool),
    Endireitar(f64),
    Virar {
        giros: u8,
        espelhar: bool,
    },
    Proporcao(usize),
    Comparar,
    Reverter,
    Desfazer,
    Refazer,
    Escrever,
    Ferramenta(Ferramenta),
    CorDaTinta(usize),
    LarguraDaTinta(f64),
    EstiloDaTinta(usize),
    /// Concluir ou cancelar.
    FecharTinta(bool),
    CopiarImagem,
    Gravar(Destino),
    /// Leu o aviso de que a edição só pode virar uma cópia.
    SeiDaCopia,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NaGaleria {
    Abrir,
    Favoritar,
    Copiar,
    Selecionar,
    Mostrar,
    Excluir,
}

pub enum Message {
    Nada,
    Pronta(isize),
    Tamanho(f64, f64),
    Esquema(ColorScheme),
    Minimizou(bool),
    /// Um clique na barra de título tirou o teclado de todos os controles.
    Focou,
    Acao(Acao),
    Digitou(String),
    Procurar,
    Acervo(u64, Arc<Acervo>, bool),
    /// Uma pasta vigiada mudou.
    Mudou,
    Escolhida(Option<PathBuf>, bool),
    Soltou(DroppedData),
    Dialogo(ContentDialogResult),
    Excluiu(Vec<PathBuf>, Result<bool, String>),
    Avisar(InfoBarSeverity, String),
    Atualizacao(Estado),
    SumirAviso,
    // Da foto aberta. O número é o dela, para o que chega depois da troca ser ignorado.
    Visor(Evento),
    Medida((u32, u32), (f32, f32)),
    Vizinhas(PathBuf, Vec<PathBuf>),
    Detalhes(u64, Box<Detalhes>, Option<Bytes>),
    Mexeu,
    /// O mouse entrou na área da foto ou saiu dela.
    Sobre(bool),
    /// A roda, quando ela passa de foto.
    Rodou(f64),
    Esconder,
    Slide(u64),
    GiroGravado(Result<(), String>),
    NovaData(u64, i64),
    DataGravada(u64, Result<(), String>),
    /// A película rolou ou mudou de tamanho.
    Tira(ScrollViewMetrics),
    /// As voltas da roda e a distância do alto da janela.
    RolarTira(f64, f64),
    Editavel(u64, Option<(Arc<Imagem>, Vec<Bytes>)>),
    Previa(u64, Arc<Imagem>, (u32, u32)),
    Recortou,
    /// Ponto da foto por onde passou a caneta; nada quando ela sobe.
    Riscou(Option<(f64, f64)>),
    /// O fim de um "Salvar como".
    Exportou(Result<PathBuf, String>),
    Campo(String),
    // Na caixa de redimensionar.
    Porcento(bool),
    Medidas(Option<f64>, Option<f64>),
    Prender,
    Formato(usize),
    Qualidade(u32),
    Estimar,
    Estimou(Conta, Option<u64>),
    Gravou(PathBuf, Destino, Result<PathBuf, String>),
}

pub type Enviar = LocalSender<Message>;

pub fn ao(e: &Enviar, a: Acao) -> Callback<()> {
    e.callback(move |()| Message::Acao(a.clone()))
}

/// O que espera a resposta do usuário.
#[derive(Clone, Debug, PartialEq)]
enum Pergunta {
    Excluir(Vec<PathBuf>),
    Substituir,
    Descartar,
    Renomear(String),
    Redimensionar(Redimensionar),
}

#[derive(Clone, Debug, PartialEq)]
struct Redimensionar {
    natural: (u32, u32),
    novo: (u32, u32),
    /// Os dois são da foto de agora.
    bytes: u64,
    extensao: String,
    /// Um lado acompanha o outro.
    presa: bool,
    /// Os campos mostram a porcentagem em vez dos pontos.
    porcento: bool,
    /// Em `FORMATOS`.
    formato: usize,
    /// Só do JPEG, de 1 a 100.
    qualidade: u32,
    estimativa: Option<u64>,
}

/// Tamanho, formato e qualidade de uma estimativa.
type Conta = ((u32, u32), usize, u32);

impl Redimensionar {
    fn conta(&self) -> Conta {
        (self.novo, self.formato, self.qualidade)
    }
}

impl Redimensionar {
    fn mudar(&mut self, m: Message) {
        let n = (f64::from(self.natural.0), f64::from(self.natural.1));
        let inteiro = |v: f64| v.round().clamp(1.0, f64::from(MAIOR)) as u32;
        match m {
            Message::Porcento(sim) => self.porcento = sim,
            Message::Formato(i) => self.formato = i,
            Message::Qualidade(q) => self.qualidade = q,
            Message::Prender => {
                self.presa = !self.presa;
                if self.presa {
                    self.novo.1 = inteiro(f64::from(self.novo.0) * n.1 / n.0);
                }
            }
            Message::Medidas(l, a) => {
                // Um campo também avisa quando é o app que o muda, com o valor que já está lá.
                let mostrado = self.campos();
                let em_pontos = |v: f64, natural: f64| inteiro(if self.porcento { v * natural / 100.0 } else { v });
                if let Some(l) = l.filter(|l| *l != mostrado.0) {
                    self.novo.0 = em_pontos(l, n.0);
                    if self.presa {
                        self.novo.1 = inteiro(f64::from(self.novo.0) * n.1 / n.0);
                    }
                } else if let Some(a) = a.filter(|a| *a != mostrado.1) {
                    self.novo.1 = em_pontos(a, n.1);
                    if self.presa {
                        self.novo.0 = inteiro(f64::from(self.novo.1) * n.0 / n.1);
                    }
                }
            }
            _ => {}
        }
    }

    /// O que os campos mostram, na unidade escolhida.
    fn campos(&self) -> (f64, f64) {
        let v = |novo: u32, natural: u32| {
            if self.porcento {
                (f64::from(novo) / f64::from(natural) * 1000.0).round() / 10.0
            } else {
                f64::from(novo)
            }
        };
        (v(self.novo.0, self.natural.0), v(self.novo.1, self.natural.1))
    }

    fn ver(&self, e: &Enviar, c: &Cores) -> StackPanel {
        const UNIDADES: [&str; 2] = ["Pixels", "Porcentagem"];
        let forte = |t: &str| texto(t, CORPO).font_weight(FontWeight::SEMI_BOLD);
        let unidade = if self.porcento { "%" } else { "px" };
        let valores = self.campos();
        let campo = |linha: i32, nome: &str, v: f64| {
            let maior = if self.porcento { 1000.0 } else { f64::from(MAIOR) };
            (
                texto(format!("{nome}  ({unidade})"), CORPO).grid_row(linha),
                NumberBox::new()
                    .grid_row(linha)
                    .grid_column(1)
                    .automation_name(nome)
                    .minimum(if self.porcento { 0.1 } else { 1.0 })
                    .maximum(maior)
                    .value(v),
            )
        };
        let (rotulo_l, campo_l) = campo(1, "Largura", valores.0);
        let (rotulo_a, campo_a) = campo(2, "Altura", valores.1);
        let elo = Border::new().grid_row(1).grid_row_span(2).grid_column(2).content(
            Grid::new().children((
                Border::new()
                    .width(20.0)
                    .height(48.0)
                    .margin(Thickness::new(24.0, 0.0, 0.0, 0.0))
                    .horizontal_alignment(HorizontalAlignment::Left)
                    .vertical_alignment(VerticalAlignment::Center)
                    .border_brush(c.fraco)
                    .border_thickness(Thickness::new(0.0, 1.0, 1.0, 1.0)),
                Button::new()
                    .style(if self.presa {
                        ButtonStyle::Accent
                    } else {
                        ButtonStyle::Default
                    })
                    .width(24.0)
                    .height(24.0)
                    .padding(0.0)
                    .horizontal_alignment(HorizontalAlignment::Right)
                    .vertical_alignment(VerticalAlignment::Center)
                    .automation_name(if self.presa {
                        "Soltar a proporção"
                    } else {
                        "Manter a proporção"
                    })
                    .on_click(e.callback(|()| Message::Prender))
                    .content(icone(glifo::ELO, 12.0)),
            )),
        );
        let jpeg = self.formato == 0;
        let nivel = match self.qualidade {
            0..=39 => "Baixa",
            40..=69 => "Média",
            _ => "Alta",
        };
        let linha = |n: i32, nome: &str, (l, a): (u32, u32), bytes: String, extensao: String| {
            keyed(
                nome,
                Grid::new()
                    .grid_row(n)
                    .columns([
                        GridLength::Pixel(105.0),
                        GridLength::STAR,
                        GridLength::Pixel(68.0),
                        GridLength::Pixel(36.0),
                    ])
                    .children((
                        forte(nome),
                        texto(format!("{l}x{a} pixels"), CORPO).grid_column(1),
                        texto(bytes, CORPO).grid_column(2),
                        texto(extensao, CORPO).grid_column(3),
                    )),
            )
        };
        let novo = self.estimativa.map_or("…".into(), visualizador::tamanho);
        StackPanel::new().width(372.0).spacing(24.0).children((
            texto("Redimensionar", 20.0).automation_heading_level(AutomationHeadingLevel::Level1),
            Grid::new()
                .columns([GridLength::Pixel(138.0), GridLength::Pixel(145.0), GridLength::STAR])
                .rows([GridLength::Auto; 3])
                .row_spacing(16.0)
                .children((
                    forte("Unidade"),
                    ComboBox::new()
                        .grid_column(1)
                        .horizontal_alignment(HorizontalAlignment::Stretch)
                        .automation_name("Unidade")
                        .items_source(UNIDADES)
                        .selected_index(usize::from(self.porcento))
                        .on_selection_changed(e.callback(|i: Option<usize>| match i {
                            Some(i) => Message::Porcento(i == 1),
                            None => Message::Nada,
                        })),
                    rotulo_l,
                    campo_l.on_value_changed(e.callback(|v| Message::Medidas(v, None))),
                    rotulo_a,
                    campo_a.on_value_changed(e.callback(|v| Message::Medidas(None, v))),
                    elo,
                )),
            Grid::new()
                .columns([GridLength::Pixel(129.0), GridLength::STAR])
                .rows([GridLength::Auto, GridLength::Auto])
                .column_spacing(24.0)
                .row_spacing(6.0)
                .children((
                    forte("Extensão de arquivo"),
                    ComboBox::new()
                        .grid_row(1)
                        .horizontal_alignment(HorizontalAlignment::Stretch)
                        .automation_name("Extensão de arquivo")
                        .items_source(FORMATOS.map(|f| f.0))
                        .selected_index(self.formato)
                        .on_selection_changed(e.callback(|i: Option<usize>| match i {
                            Some(i) => Message::Formato(i.min(FORMATOS.len() - 1)),
                            None => Message::Nada,
                        })),
                    StackPanel::new()
                        .grid_column(1)
                        .orientation(Orientation::Horizontal)
                        .spacing(8.0)
                        .opacity(if jpeg { 1.0 } else { 0.4 })
                        .children((
                            forte("Qualidade"),
                            texto(format!("{}% ({nivel})", self.qualidade), CORPO),
                        )),
                    Slider::new()
                        .grid_row(1)
                        .grid_column(1)
                        .is_enabled(jpeg)
                        .minimum(1.0)
                        .maximum(100.0)
                        .step_frequency(1.0)
                        .value(f64::from(self.qualidade))
                        .automation_name("Qualidade")
                        .on_value_changed(e.callback(|v: f64| Message::Qualidade(v as u32))),
                )),
            Border::new()
                .background(c.grupo)
                .corner_radius(CANTO)
                .padding(Thickness::new(16.0, 14.0, 12.0, 14.0))
                .content(
                    Grid::new()
                        .rows([GridLength::Auto, GridLength::Auto])
                        .row_spacing(10.0)
                        .keyed_children([
                            linha(
                                0,
                                "Atual",
                                self.natural,
                                visualizador::tamanho(self.bytes),
                                self.extensao.clone(),
                            ),
                            linha(1, "Novo", self.novo, novo, format!(".{}", FORMATOS[self.formato].1[0])),
                        ]),
                ),
        ))
    }
}

pub struct Janela {
    janela: isize,
    dados: Rc<Dados>,
    esquema: ColorScheme,
    tamanho: (f64, f64),
    escala: f64,

    acervo: Arc<Acervo>,
    /// A leitura em andamento; uma nova faz a anterior parar.
    leitura: Arc<AtomicU64>,
    lendo: bool,
    /// As pastas mudaram durante a leitura.
    reler: bool,
    vigia: Option<Vigia>,
    /// Aberto por um arquivo, o app não toca na galeria até ela ser pedida.
    galeria_pedida: bool,

    pagina: Pagina,
    busca: String,
    espera: Option<ComponentTimer>,
    vistos: Rc<Vec<u32>>,
    linhas: Rc<Vec<Linha>>,
    marcadas: Rc<HashSet<u32>>,
    marcando: bool,
    /// De onde vai a marcação com Shift.
    ancora: Option<u32>,

    aberto: Option<Aberto>,
    editor: Option<Editor>,
    /// Giros a gravar, um por arquivo, e se há um sendo gravado.
    giros: Vec<(PathBuf, Tipo, Orientacao)>,
    girando: bool,
    /// Datas a gravar, na mesma fila dos giros: os dois trocam o arquivo.
    datas: Vec<(u64, PathBuf, i64)>,

    configurando: bool,
    pontas: [Ponta; 2],
    pergunta: Option<Pergunta>,
    /// Conta para estimar o tamanho do arquivo, e se uma estimativa está sendo feita.
    conta: Option<ComponentTimer>,
    estimando: bool,
    avisos: Vec<(InfoBarSeverity, String)>,
    atualizacao: Estado,
    /// Conta para o aviso atual sumir. Os de erro ficam até o usuário fechar.
    sumico: Option<ComponentTimer>,
    campo_busca: ElementRef<TextBox>,
    /// Muda quando a moldura precisa ser refeita.
    versao: u64,
    pronta: RefCell<Option<(u64, View)>>,
    /// Chegaram escolhas feitas em outra janela, e esta ainda não as mostra.
    de_fora: bool,
    /// As pastas que a galeria mostra agora.
    vigiadas: Vec<PathBuf>,
}

impl Component for Janela {
    type Input = ();
    type Message = Message;

    fn create(_: &(), context: &ComponentContext<Self>) -> Self {
        let mut j = Self {
            janela: 0,
            dados: Rc::new(Dados::ler()),
            esquema: ColorScheme::Dark,
            tamanho: TAMANHO,
            escala: 1.0,
            acervo: Arc::default(),
            leitura: Arc::default(),
            lendo: false,
            reler: false,
            vigia: None,
            galeria_pedida: false,
            pagina: Pagina::Galeria,
            busca: String::new(),
            espera: None,
            vistos: Rc::default(),
            linhas: Rc::default(),
            marcadas: Rc::default(),
            marcando: false,
            ancora: None,
            aberto: None,
            editor: None,
            giros: Vec::new(),
            girando: false,
            datas: Vec::new(),
            configurando: false,
            pontas: PONTAS,
            pergunta: None,
            conta: None,
            estimando: false,
            avisos: Vec::new(),
            atualizacao: Estado::default(),
            sumico: None,
            campo_busca: ElementRef::new(),
            versao: 0,
            pronta: RefCell::new(None),
            de_fora: false,
            vigiadas: Vec::new(),
        };
        _ = context.run_window(|w| {
            sistema::por_icone(w.as_raw() as isize);
            Message::Pronta(w.as_raw() as isize)
        });
        let pedida = std::env::args_os().nth(1).map(PathBuf::from).filter(|p| p.is_file());
        match pedida.and_then(|p| std::path::absolute(p).ok()) {
            Some(p) => j.abrir_arquivo(p, context),
            None => j.pedir_galeria(context),
        }
        j
    }

    fn update(&mut self, m: Message, context: &ComponentContext<Self>) {
        // O que só mexe com a foto aberta não refaz a galeria por trás dela.
        let so_do_visor = matches!(
            m,
            Message::Nada
                | Message::Visor(_)
                | Message::Medida(..)
                | Message::Mexeu
                | Message::Sobre(_)
                | Message::Rodou(_)
                | Message::Estimar
                | Message::Estimou(..)
                | Message::Esconder
                | Message::Slide(_)
                | Message::Detalhes(..)
                | Message::Vizinhas(..)
                | Message::Tira(_)
                | Message::RolarTira(..)
                | Message::NovaData(..)
                | Message::Editavel(..)
                | Message::Previa(..)
                | Message::Recortou
                | Message::Riscou(_)
                | Message::Minimizou(_)
                | Message::Focou
        ) || self.aberto.is_some()
            && matches!(
                m,
                Message::Acao(
                    Acao::Passar(_)
                        | Acao::Ampliar(_)
                        | Acao::Ajustar
                        | Acao::Real
                        | Acao::Info
                        | Acao::MudarData
                        | Acao::RodasDaData
                        | Acao::RodasDaHora
                        | Acao::Ajuste(..)
                        | Acao::Aba(_)
                        | Acao::Filtro(_)
                        | Acao::Zoom(_)
                        | Acao::Endireitar(_)
                        | Acao::LarguraDaTinta(_)
                        | Acao::CorDaTinta(_)
                        | Acao::EstiloDaTinta(_)
                        | Acao::MaisFiltros
                )
            );
        if !so_do_visor {
            self.versao += 1;
        }
        match m {
            Message::Nada => {}
            Message::Pronta(j) => {
                self.janela = j;
                self.escala = sistema::escala(j);
                self.seguir_janela(context);
            }
            Message::Tamanho(l, a) => {
                let escala = if self.janela == 0 {
                    1.0
                } else {
                    sistema::escala(self.janela)
                };
                if (l, a) != self.tamanho || escala != self.escala {
                    let largura = l != self.tamanho.0;
                    (self.tamanho, self.escala) = ((l, a), escala);
                    if largura {
                        self.arrumar();
                    }
                }
            }
            Message::Esquema(e) => {
                self.esquema = e;
                if let Some(a) = &self.aberto {
                    a.visor.tela().fundo(self.fundo());
                }
            }
            Message::Focou => {
                if self.editor.is_none() && self.pergunta.is_none() && !self.configurando {
                    self.focar();
                }
            }
            Message::Minimizou(sim) => {
                if let Some(a) = &self.aberto {
                    a.visor.pausar(sim);
                }
            }
            Message::Acao(a) => self.agir(a, context),
            Message::Digitou(t) => {
                if t != self.busca {
                    self.busca = t;
                    self.espera = Some(context.set_timeout(DIGITACAO, Message::Procurar));
                }
            }
            Message::Procurar => {
                self.espera = None;
                if !matches!(self.pagina, Pagina::Galeria | Pagina::Favoritos | Pagina::Pasta(_)) {
                    self.pagina = Pagina::Galeria;
                }
                self.filtrar();
            }
            Message::Acervo(n, a, fim) => {
                if n == self.leitura.load(Relaxed) {
                    self.receber(a);
                    if fim {
                        self.lendo = false;
                        if std::mem::take(&mut self.reler) {
                            self.ler(context);
                        }
                    }
                }
            }
            Message::Mudou => {
                if self.lendo {
                    self.reler = true;
                } else {
                    self.ler(context);
                }
            }
            Message::Escolhida(None, _) => {}
            Message::Escolhida(Some(p), true) => self.somar_pasta(p, context),
            Message::Escolhida(Some(p), false) => self.abrir_arquivo(p, context),
            Message::Soltou(d) => {
                if let DroppedData::StorageItems(v) = d
                    && let Some(i) = v.first()
                {
                    let p = PathBuf::from(&i.path);
                    if p.is_dir() {
                        self.somar_pasta(p, context);
                    } else if p.is_file() {
                        self.abrir_arquivo(p, context);
                    }
                }
            }
            Message::Dialogo(r) => {
                let p = self.pergunta.take();
                if r == ContentDialogResult::Primary {
                    match p {
                        Some(Pergunta::Excluir(v)) => self.excluir(v, context),
                        Some(Pergunta::Substituir) => self.gravar(Destino::Original, context),
                        Some(Pergunta::Descartar) => self.sair_da_edicao(),
                        Some(Pergunta::Renomear(nome)) => self.renomear(&nome, context),
                        Some(Pergunta::Redimensionar(r)) => self.salvar_como(Some(&r), context),
                        None => {}
                    }
                }
                self.focar();
            }
            Message::Excluiu(v, r) => match r {
                Ok(true) => {
                    self.tirar(&v, context);
                    self.marcando = false;
                    self.marcadas = Rc::default();
                    self.update(Message::Mudou, context);
                }
                Ok(false) => {}
                Err(e) => self.avisar(InfoBarSeverity::Error, e),
            },
            Message::Avisar(s, t) => self.avisar(s, t),
            Message::Atualizacao(e) => {
                self.atualizacao = e;
                self.versao += 1;
            }
            Message::SumirAviso => {
                self.avisos.clear();
                self.sumico = None;
            }
            Message::Campo(t) => {
                if let Some(Pergunta::Renomear(nome)) = &mut self.pergunta {
                    *nome = t;
                }
            }
            Message::Estimar => self.estimar(context),
            Message::Estimou(conta, bytes) => {
                self.estimando = false;
                if let Some(Pergunta::Redimensionar(r)) = &mut self.pergunta {
                    if r.conta() == conta {
                        r.estimativa = bytes;
                    } else if self.conta.is_none() {
                        // Mudou enquanto a conta era feita.
                        self.estimar(context);
                    }
                }
            }
            m @ (Message::Porcento(_)
            | Message::Medidas(..)
            | Message::Prender
            | Message::Formato(_)
            | Message::Qualidade(_)) => {
                if let Some(Pergunta::Redimensionar(r)) = &mut self.pergunta {
                    let antes = r.conta();
                    r.mudar(m);
                    if r.conta() != antes {
                        self.pedir_estimativa(context);
                    }
                }
            }
            outra => self.no_visor(outra, context),
        }
        if std::mem::take(&mut self.de_fora) {
            self.mostrar_dados(context);
        }
        let passa = matches!(
            self.avisos.first(),
            Some((InfoBarSeverity::Success | InfoBarSeverity::Informational, _))
        );
        if !passa {
            self.sumico = None;
        } else if self.sumico.is_none() {
            self.sumico = Some(context.set_timeout(AVISO, Message::SumirAviso));
        }
    }

    fn view(&self, _: &(), context: &mut ViewContext<Self>) -> View {
        let e = context.sender();
        context.window_title(self.titulo());
        context.window_visuals(
            WindowVisuals::new()
                .client_size(TAMANHO.0, TAMANHO.1)
                .constraints(WindowConstraints {
                    min_width: Some(MINIMO.0),
                    min_height: Some(MINIMO.1),
                    max_width: None,
                    max_height: None,
                })
                .backdrop(SystemBackdrop::Mica)
                .theme(match self.dados.tema {
                    Tema::Sistema => WindowTheme::System,
                    Tema::Claro => WindowTheme::Light,
                    Tema::Escuro => WindowTheme::Dark,
                }),
        );
        context.on_window_size(context.callback(|t: WindowSize| Message::Tamanho(t.width, t.height)));
        context.on_color_scheme(context.callback(Message::Esquema));

        let com_foto = self.aberto.is_some();
        let mut camadas = Vec::new();
        if !self.aberto.as_ref().is_some_and(|a| a.cheia) {
            camadas.push(keyed("barra", self.barra_de_titulo(&e)));
        }
        // Só existe depois de pedida: quem abre uma foto pelo Explorador não paga por ela.
        if self.galeria_pedida {
            camadas.push(keyed(
                "corpo",
                Border::new()
                    .grid_row(1)
                    .opacity(if com_foto { 0.0 } else { 1.0 })
                    .is_hit_test_visible(!com_foto)
                    .content(self.moldura(&e)),
            ));
        }
        if let Some(a) = &self.aberto {
            camadas.push(keyed("visor", self.ver_foto(a, context).grid_row(1)));
        }
        if let Some(t) = self.aviso_da_copia(&e) {
            camadas.push(keyed("copia", t.grid_row_span(2)));
        }
        if self.configurando {
            camadas.push(keyed(
                "configurar",
                Border::new()
                    .grid_row(1)
                    .background(cores(self.esquema).fundo)
                    .content(self.pagina_de_ajustes(&e)),
            ));
        }
        if let Some((peso, texto)) = self.avisos.first() {
            camadas.push(keyed(
                "aviso",
                InfoBar::new()
                    .grid_row(1)
                    .vertical_alignment(VerticalAlignment::Bottom)
                    .horizontal_alignment(HorizontalAlignment::Center)
                    .margin(Thickness::new(24.0, 0.0, 24.0, 120.0))
                    .is_open(true)
                    .severity(*peso)
                    .message(texto)
                    .on_closed(ao(&e, Acao::FecharAviso)),
            ));
        }
        let (editando, voltar) = (self.editor.is_some(), self.pode_voltar());
        let (perguntando, configurando) = (self.pergunta.is_some(), self.configurando);
        let envio = e.clone();
        Border::new()
            .background(Color::transparent())
            .drop_policy(
                DragDropPolicy::new()
                    .storage_items(DragDropAction::new(DragDropOperation::Copy).caption("Abrir no SharkFotos")),
            )
            .on_drop(e.callback(Message::Soltou))
            .on_preview_key_down(RoutedCallback::new(move |i: KeyEventInfo| {
                if perguntando {
                    return false;
                }
                let ctrl = i.modifiers.contains(InputModifiers::CONTROL);
                let acao = if configurando {
                    (i.key == VirtualKey::ESCAPE).then_some(Acao::Voltar)
                } else if com_foto {
                    visualizador::tecla(i.key, ctrl, i.modifiers.contains(InputModifiers::SHIFT), editando)
                } else {
                    match i.key {
                        VirtualKey::F if ctrl => return envio.send(Message::Acao(Acao::Ir(Pagina::Galeria))),
                        VirtualKey::O if ctrl => Some(Acao::EscolherArquivo),
                        VirtualKey::ESCAPE if voltar => Some(Acao::Voltar),
                        _ => None,
                    }
                };
                acao.is_some_and(|a| envio.send(Message::Acao(a)))
            }))
            .content(
                Grid::new()
                    .rows([GridLength::Auto, GridLength::STAR])
                    .keyed_children(camadas),
            )
            .content_dialog(self.dialogo(&e))
    }
}

impl Janela {
    fn titulo(&self) -> String {
        match &self.aberto {
            Some(a) => format!("{} – SharkFotos", a.nome()),
            None => "SharkFotos".into(),
        }
    }

    fn fundo(&self) -> [f32; 3] {
        let c = cores(self.esquema).fundo;
        [c.r, c.g, c.b].map(|v| f32::from(v) / 255.0)
    }

    fn avisar(&mut self, s: InfoBarSeverity, t: impl Into<String>) {
        self.avisos = vec![(s, t.into())];
        self.sumico = None;
    }

    fn mudar_dados(&mut self, f: impl FnOnce(&mut Dados)) {
        match Rc::make_mut(&mut self.dados).mudar(f) {
            Ok(veio) => self.de_fora |= veio,
            Err(e) => self.avisar(
                InfoBarSeverity::Warning,
                format!("Não foi possível guardar as suas escolhas: {e}"),
            ),
        }
    }

    /// Refaz o que depende das escolhas que vieram de outra janela.
    fn mostrar_dados(&mut self, context: &ComponentContext<Self>) {
        self.versao += 1;
        self.filtrar();
        self.regrar();
        self.seguir_roda(context);
        if self.galeria_pedida && self.vigiadas != self.raizes() {
            self.ler(context);
            self.vigiar(context);
        }
    }

    /// As pastas mostradas: as escolhidas ou, enquanto não houver escolha, *Imagens*.
    fn raizes(&self) -> Vec<PathBuf> {
        match &self.dados.pastas {
            Some(v) => v.clone(),
            None => sistema::imagens().into_iter().collect(),
        }
    }

    fn pedir_galeria(&mut self, context: &ComponentContext<Self>) {
        if !self.galeria_pedida {
            self.galeria_pedida = true;
            self.ler(context);
            self.vigiar(context);
        }
    }

    fn vigiar(&mut self, context: &ComponentContext<Self>) {
        let c = context.completion();
        self.vigiadas = self.raizes();
        self.vigia = vigia::vigiar(self.vigiadas.clone(), move || _ = c.clone().complete(Message::Mudou));
    }

    fn ler(&mut self, context: &ComponentContext<Self>) {
        let n = self.leitura.fetch_add(1, Relaxed) + 1;
        self.lendo = true;
        let (vez, antes, raizes) = (Arc::clone(&self.leitura), Arc::clone(&self.acervo), self.raizes());
        let c = context.completion();
        let enviar = move |a: &Acervo, fim| {
            vez.load(Relaxed) == n && c.clone().complete(Message::Acervo(n, Arc::new(a.clone()), fim))
        };
        let primeira = antes.itens.is_empty();
        _ = std::thread::Builder::new().name("acervo".into()).spawn(move || {
            let antes = if primeira {
                let a = Acervo::guardado();
                if !a.itens.is_empty() {
                    enviar(&a, false);
                }
                Arc::new(a)
            } else {
                antes
            };
            let mut a = Acervo::varrer(&raizes, &antes);
            let mudou = a != *antes;
            if mudou && !enviar(&a, false) {
                return;
            }
            // Datas e tamanhos podem esperar: não disputam o disco nem o processador com o que está na tela.
            sistema::em_segundo_plano();
            let mut completou = false;
            a.completar(&mut |a| {
                completou = true;
                enviar(a, false)
            });
            if mudou || completou {
                a.guardar();
            }
            enviar(&a, true);
            if primeira {
                miniaturas::arrumar();
            }
        });
    }

    fn receber(&mut self, a: Arc<Acervo>) {
        if *a == *self.acervo {
            return;
        }
        // Os números mudam: as marcadas são achadas de novo pelo caminho.
        let marcadas: HashSet<PathBuf> = self.marcadas.iter().map(|&i| self.acervo.caminho(i as usize)).collect();
        self.acervo = a;
        self.marcadas = Rc::default();
        self.ancora = None;
        self.filtrar();
        if !marcadas.is_empty() {
            let v = self.vistos.iter().copied();
            self.marcadas = Rc::new(
                v.filter(|&i| marcadas.contains(&self.acervo.caminho(i as usize)))
                    .collect(),
            );
        }
    }

    /// Escolhe as fotos da página e as reparte em linhas.
    fn filtrar(&mut self) {
        let a = &self.acervo;
        let mut v = match &self.pagina {
            Pagina::Pasta(p) => a.da_pasta(p),
            Pagina::Favoritos => (0..a.itens.len() as u32)
                .filter(|&i| self.dados.favoritos.contains(&a.caminho(i as usize)))
                .collect(),
            _ => (0..a.itens.len() as u32).collect(),
        };
        if !self.busca.trim().is_empty() {
            let achadas: HashSet<u32> = a.procurar(&self.busca).into_iter().collect();
            v.retain(|i| achadas.contains(i));
        }
        self.vistos = Rc::new(v);
        self.arrumar();
    }

    fn arrumar(&mut self) {
        self.linhas = Rc::new(grade::montar(
            &self.acervo,
            &self.vistos,
            self.largura_da_grade(),
            galeria::altura(self.dados.tamanho),
            self.dados.quadradas,
        ));
    }

    fn largura_da_grade(&self) -> f64 {
        (self.tamanho.0 - LATERAL - MARGEM * 2.0).max(200.0)
    }

    fn somar_pasta(&mut self, p: PathBuf, context: &ComponentContext<Self>) {
        self.por_em_dia();
        let mut v = self.raizes();
        if v.iter().any(|r| p.starts_with(r)) {
            self.avisar(InfoBarSeverity::Informational, "Esta pasta já aparece na galeria.");
        } else {
            v.push(p);
            self.mudar_pastas(v, context);
        }
    }

    /// Antes de mudar uma lista inteira, traz o que outra janela tiver posto nela.
    fn por_em_dia(&mut self) {
        self.de_fora |= Rc::make_mut(&mut self.dados).por_em_dia().unwrap_or(false);
    }

    fn mudar_pastas(&mut self, v: Vec<PathBuf>, context: &ComponentContext<Self>) {
        self.mudar_dados(|d| d.pastas = Some(v));
        self.galeria_pedida = true;
        self.ler(context);
        self.vigiar(context);
    }

    fn escolher(&self, pasta: bool, context: &ComponentContext<Self>) {
        let (janela, c) = (self.janela, context.completion());
        std::thread::spawn(move || _ = c.complete(Message::Escolhida(sistema::escolher(janela, pasta), pasta)));
    }

    fn pode_voltar(&self) -> bool {
        if self.configurando {
            return true;
        }
        if self.aberto.is_some() {
            // Na tinta há "Cancelar", e quem veio do Explorador não tem para onde voltar.
            return match &self.editor {
                Some(ed) => ed.tinta.is_none(),
                None => self.galeria_pedida,
            };
        }
        self.marcando || matches!(self.pagina, Pagina::Pasta(_)) || !self.busca.is_empty()
    }

    fn ir(&mut self, p: Pagina) {
        self.pagina = p;
        self.marcando = false;
        self.marcadas = Rc::default();
        self.ancora = None;
        self.filtrar();
    }

    fn agir(&mut self, a: Acao, context: &ComponentContext<Self>) {
        match a {
            Acao::Ir(p) => {
                self.busca.clear();
                let galeria = p == Pagina::Galeria;
                self.ir(p);
                if galeria {
                    _ = self.campo_busca.request_focus();
                }
            }
            Acao::Configurar(sim) => {
                self.configurando = sim;
                self.regrar();
                self.seguir_roda(context);
                if !sim {
                    self.focar();
                }
            }
            Acao::Galeria => {
                self.pedir_galeria(context);
                self.fechar_foto(context);
            }
            Acao::RodaPassa(sim) => self.mudar_dados(|d| d.roda_passa = sim),
            Acao::Encher(sim) => self.mudar_dados(|d| d.encher = sim),
            Acao::Voltar => {
                if self.configurando {
                    self.agir(Acao::Configurar(false), context);
                } else if self.aberto.is_some() {
                    self.fechar_foto(context);
                } else if self.marcando {
                    self.marcando = false;
                    self.marcadas = Rc::default();
                } else if !self.busca.is_empty() {
                    self.busca.clear();
                    self.filtrar();
                } else if matches!(self.pagina, Pagina::Pasta(_)) {
                    self.ir(Pagina::Pastas);
                }
            }
            Acao::FecharAviso => self.avisos.clear(),
            Acao::EscolherArquivo => self.escolher(false, context),
            Acao::EscolherPasta => self.escolher(true, context),
            Acao::Tocar(n, marcar) => self.tocar(n, marcar, context),
            Acao::Selecionar(sim) => {
                self.marcando = sim;
                self.marcadas = Rc::default();
                self.ancora = None;
            }
            Acao::MarcarTudo => {
                self.marcando = true;
                self.marcadas = Rc::new(self.vistos.iter().copied().collect());
            }
            Acao::MarcarGrupo(de, n) => {
                let grupo = &self.vistos[de as usize..(de + n) as usize];
                let m = Rc::make_mut(&mut self.marcadas);
                if grupo.iter().all(|i| m.contains(i)) {
                    grupo.iter().for_each(|i| _ = m.remove(i));
                } else {
                    m.extend(grupo);
                }
            }
            Acao::FavoritarMarcadas => {
                let v = self.caminhos_marcados();
                let todas = v.iter().all(|p| self.dados.favoritos.contains(p));
                self.mudar_dados(|d| {
                    for p in v {
                        if todas {
                            d.favoritos.remove(&p);
                        } else {
                            d.favoritos.insert(p);
                        }
                    }
                });
                self.agir(Acao::Selecionar(false), context);
                self.filtrar();
            }
            Acao::CopiarMarcadas => {
                let v = self.caminhos_marcados();
                self.copiar(&v);
            }
            Acao::ExcluirMarcadas => {
                let v = self.caminhos_marcados();
                self.pedir_exclusao(v, context);
            }
            Acao::Tamanho(n) => {
                self.mudar_dados(|d| d.tamanho = n);
                self.arrumar();
            }
            Acao::Quadradas(sim) => {
                self.mudar_dados(|d| d.quadradas = sim);
                self.arrumar();
            }
            Acao::TirarPasta(p) => {
                self.por_em_dia();
                let v = self.raizes().into_iter().filter(|r| *r != p).collect();
                self.mudar_pastas(v, context);
            }
            Acao::Tema(t) => self.mudar_dados(|d| d.tema = t),
            Acao::AtualizarSozinho(sim) => {
                if sim != self.dados.atualizar {
                    self.mudar_dados(|d| d.atualizar = sim);
                }
            }
            Acao::Atualizar => {
                let c = context.completion();
                self.atualizacao = self
                    .atualizacao
                    .agir(move |e| _ = c.clone().complete(Message::Atualizacao(e)));
                self.versao += 1;
            }
            Acao::ConfirmarExclusao(sim) => {
                if sim != self.dados.confirmar_exclusao {
                    self.mudar_dados(|d| d.confirmar_exclusao = sim);
                }
            }
            Acao::SeiDaCopia => {
                self.mudar_dados(|d| d.avisou_da_copia = true);
                self.focar();
            }
            Acao::Apresentacao(n) => self.mudar_dados(|d| d.apresentacao = n),
            Acao::Pelicula => {
                let sim = !self.dados.tira;
                self.mudar_dados(|d| d.tira = sim);
            }
            Acao::NaGaleria(n, o_que) => self.na_galeria(n, o_que, context),
            Acao::Registrar => match sistema::registrar() {
                Ok(()) => sistema::abrir_padroes(),
                Err(e) => self.avisar(InfoBarSeverity::Error, e),
            },
            outra => self.agir_na_foto(outra, context),
        }
    }

    fn tocar(&mut self, n: u32, marcar: bool, context: &ComponentContext<Self>) {
        let Some(&i) = self.vistos.get(n as usize) else { return };
        if !self.marcando && !marcar && !sistema::ctrl() && !sistema::shift() {
            let lista = Lista::Acervo(Arc::clone(&self.acervo), Rc::clone(&self.vistos));
            self.abrir_lista(lista, n as usize, context);
            return;
        }
        self.marcando = true;
        let m = Rc::make_mut(&mut self.marcadas);
        match self.ancora.filter(|_| sistema::shift()) {
            Some(a) => m.extend(&self.vistos[a.min(n) as usize..=a.max(n) as usize]),
            None => {
                if !m.remove(&i) {
                    m.insert(i);
                }
                self.ancora = Some(n);
            }
        }
        if self.marcadas.is_empty() {
            self.marcando = false;
        }
    }

    fn na_galeria(&mut self, n: u32, o_que: NaGaleria, context: &ComponentContext<Self>) {
        let Some(&i) = self.vistos.get(n as usize) else { return };
        let p = self.acervo.caminho(i as usize);
        match o_que {
            NaGaleria::Abrir => {
                let lista = Lista::Acervo(Arc::clone(&self.acervo), Rc::clone(&self.vistos));
                self.abrir_lista(lista, n as usize, context);
            }
            NaGaleria::Favoritar => {
                self.mudar_dados(|d| {
                    if !d.favoritos.remove(&p) {
                        d.favoritos.insert(p);
                    }
                });
                self.filtrar();
            }
            NaGaleria::Copiar => self.copiar(&[p]),
            NaGaleria::Selecionar => self.tocar(n, true, context),
            NaGaleria::Mostrar => _ = std::thread::spawn(move || sistema::mostrar_no_explorador(&p)),
            NaGaleria::Excluir => self.pedir_exclusao(vec![p], context),
        }
    }

    fn caminhos_marcados(&self) -> Vec<PathBuf> {
        // Na ordem da tela.
        let v = self.vistos.iter().filter(|i| self.marcadas.contains(i));
        v.map(|&i| self.acervo.caminho(i as usize)).collect()
    }

    fn copiar(&mut self, v: &[PathBuf]) {
        if sistema::copiar(self.janela, v) {
            let t = if v.len() == 1 {
                "Foto copiada.".into()
            } else {
                format!("{} fotos copiadas.", v.len())
            };
            self.avisar(InfoBarSeverity::Success, t);
        } else {
            self.avisar(
                InfoBarSeverity::Error,
                "A área de transferência está ocupada por outro programa. Tente de novo.",
            );
        }
    }

    fn pedir_exclusao(&mut self, v: Vec<PathBuf>, context: &ComponentContext<Self>) {
        if v.is_empty() {
        } else if self.dados.confirmar_exclusao {
            self.pergunta = Some(Pergunta::Excluir(v));
        } else {
            self.excluir(v, context);
        }
    }

    fn excluir(&mut self, v: Vec<PathBuf>, context: &ComponentContext<Self>) {
        // Uma animação lê o arquivo enquanto toca.
        if let Some(a) = &self.aberto {
            a.visor.parar_animacao();
        }
        let (janela, c) = (self.janela, context.completion());
        std::thread::spawn(move || {
            let r = sistema::excluir(janela, &v);
            _ = c.complete(Message::Excluiu(v, r));
        });
    }

    fn pedir_estimativa(&mut self, context: &ComponentContext<Self>) {
        if let Some(Pergunta::Redimensionar(r)) = &mut self.pergunta {
            r.estimativa = None;
            self.conta = Some(context.set_timeout(CONTA, Message::Estimar));
        }
    }

    /// Uma de cada vez: cada conta abre e comprime a foto inteira.
    fn estimar(&mut self, context: &ComponentContext<Self>) {
        self.conta = None;
        let (Some(a), Some(Pergunta::Redimensionar(r)), false) = (&self.aberto, &self.pergunta, self.estimando) else {
            return;
        };
        self.estimando = true;
        let (p, conta, c) = (a.caminho(), r.conta(), context.completion());
        std::thread::spawn(move || {
            let (novo, formato, qualidade) = conta;
            let b = arquivo::estimar(&p, novo, FORMATOS[formato].1[0], qualidade as f32 / 100.0);
            _ = c.complete(Message::Estimou(conta, b));
        });
    }

    fn dialogo(&self, e: &Enviar) -> ContentDialog {
        let base = ContentDialog::new()
            .close_button_text("Cancelar")
            .default_button(ContentDialogButton::Primary)
            .is_open(self.pergunta.is_some())
            .on_closed(e.callback(Message::Dialogo));
        match &self.pergunta {
            None => base,
            Some(Pergunta::Excluir(v)) => base
                .title(if v.len() == 1 {
                    "Excluir esta foto?".to_string()
                } else {
                    format!("Excluir {} fotos?", v.len())
                })
                .primary_button_text("Excluir")
                .content(
                    TextBlock::new()
                        .text(if v.len() == 1 {
                            "Ela vai para a Lixeira do Windows, de onde pode ser restaurada."
                        } else {
                            "Elas vão para a Lixeira do Windows, de onde podem ser restauradas."
                        })
                        .text_wrapping(TextWrapping::Wrap),
                ),
            Some(Pergunta::Descartar) => base
                .title("Sair sem salvar?")
                .primary_button_text("Descartar")
                .close_button_text("Continuar editando")
                .content("As mudanças feitas nesta foto serão perdidas."),
            Some(Pergunta::Renomear(nome)) => base
                .title("Renomear")
                .primary_button_text("Renomear")
                .is_primary_button_enabled(!nome.trim().is_empty())
                .content(
                    TextBox::new()
                        .width(380.0)
                        .automation_name("Nome novo")
                        .text(nome)
                        .on_text_changed(e.callback(|t: Rc<str>| Message::Campo(t.to_string()))),
                ),
            Some(Pergunta::Redimensionar(r)) => base
                .primary_button_text("Salvar")
                .content(r.ver(e, &cores(self.esquema))),
            Some(Pergunta::Substituir) => base
                .title("Substituir a foto original?")
                .primary_button_text("Substituir")
                .content(
                    TextBlock::new()
                        .text("A versão de antes da edição não poderá ser recuperada. Para ficar com as duas, salve uma cópia.")
                        .text_wrapping(TextWrapping::Wrap),
                ),
        }
    }

    fn barra_de_titulo(&self, e: &Enviar) -> TitleBar {
        let c = cores(self.esquema);
        // Na edição os botões ficam mais juntos, como no Fotos.
        let vao = if self.editor.is_some() { 0.0 } else { 4.0 };
        let faixa = |v: Vec<KeyedView>| {
            StackPanel::new()
                .orientation(Orientation::Horizontal)
                .spacing(vao)
                .margin(Thickness::new(6.0, 0.0, 8.0, 0.0))
                .vertical_alignment(VerticalAlignment::Center)
                .keyed_children(v)
        };
        let marca = || {
            Image::new()
                .source_data(EncodedImage::from_static(include_bytes!(
                    "../../assets/sharkfotos-mini.png"
                )))
                .width(20.0)
                .height(20.0)
        };
        let (esquerda, meio, direita) = match (&self.aberto, &self.editor) {
            _ if self.configurando => (
                vec![keyed(
                    "titulo",
                    texto("Configurações", 24.0)
                        .font_weight(FontWeight::SEMI_BOLD)
                        .margin(Thickness::new(
                            (ajustes::margem(self.tamanho.0) - 56.0).max(0.0),
                            0.0,
                            0.0,
                            0.0,
                        ))
                        .automation_heading_level(AutomationHeadingLevel::Level1),
                )],
                keyed("nada", Border::new()),
                Vec::new(),
            ),
            (Some(a), Some(ed)) => (
                self.barra_da_edicao(ed, e, &c),
                match &ed.tinta {
                    Some(t) => keyed("estojo", self.estojo(t, e)),
                    None => keyed("nome", linha(a.nome(), LEGENDA)),
                },
                self.salvar_da_edicao(ed, a, e),
            ),
            (Some(a), None) => (
                self.ferramentas(a, e),
                keyed(
                    "nome",
                    // No meio da janela, e não do espaço entre os botões.
                    linha(a.nome(), LEGENDA).margin(Thickness::new(0.0, 0.0, 32.0, 0.0)),
                ),
                vec![keyed("abrir", visualizador::botao_abrir_com(e))],
            ),
            (None, _) => (
                vec![
                    keyed("marca", marca().margin(Thickness::new(8.0, 0.0, 8.0, 0.0))),
                    keyed("app", texto("SharkFotos", LEGENDA)),
                ],
                keyed(
                    "busca",
                    TextBox::new()
                        .width((self.tamanho.0 - 560.0).clamp(180.0, 520.0))
                        .element_ref(&self.campo_busca)
                        .automation_name("Pesquisar")
                        .placeholder_text("Pesquisar por nome ou pasta")
                        .text(&self.busca)
                        .on_text_changed(e.callback(|t: Rc<str>| Message::Digitou(t.to_string()))),
                ),
                Vec::new(),
            ),
        };
        // O controle guarda 48 pontos para arrastar a janela, que o Fotos não deixa vazios.
        let direita = match self.aberto {
            Some(_) => faixa(direita).margin(Thickness::new(6.0, 0.0, -40.0, 0.0)),
            None => faixa(direita),
        };
        TitleBar::new()
            .height(48.0)
            // A moldura da janela já ocupa um ponto em cima.
            .margin(Thickness::new(0.0, -1.0, 0.0, 0.0))
            .preferred_height(WindowTitleBarHeight::Tall)
            .is_back_button_visible(self.pode_voltar())
            .on_back_requested(ao(e, Acao::Voltar))
            .left_header(faixa(esquerda).margin(Thickness::new(
                if self.editor.is_some() && self.pode_voltar() {
                    -3.0
                } else {
                    6.0
                },
                0.0,
                8.0,
                0.0,
            )))
            .content(
                Grid::new()
                    .horizontal_alignment(HorizontalAlignment::Center)
                    .vertical_alignment(VerticalAlignment::Center)
                    .keyed_children([meio]),
            )
            .right_header(direita)
    }

    /// Navegação à esquerda e a página, refeitas só quando algo delas muda.
    fn moldura(&self, e: &Enviar) -> View {
        let mut pronta = self.pronta.borrow_mut();
        if let Some((v, tela)) = &*pronta
            && *v == self.versao
        {
            return tela.clone();
        }
        let c = cores(self.esquema);
        let chave = match &self.pagina {
            Pagina::Pasta(p) => p.to_string_lossy().into_owned(),
            p => format!("{p:?}"),
        };
        let corpo = match self.pagina {
            Pagina::Pastas => self.pagina_das_pastas(e),
            _ => self.pagina_de_fotos(e),
        };
        let tela: View = Grid::new()
            .columns([GridLength::Pixel(LATERAL), GridLength::STAR])
            .children((
                self.lateral(&c, e),
                Border::new()
                    .grid_column(1)
                    .background(c.camada)
                    .border_brush(ThemeBrush::CardStroke)
                    .border_thickness(Thickness::new(1.0, 1.0, 0.0, 0.0))
                    .corner_radius(CornerRadius::new(CANTO, 0.0, 0.0, 0.0))
                    .content(Grid::new().keyed_children([keyed(chave, corpo)])),
            ))
            .into();
        *pronta = Some((self.versao, tela.clone()));
        tela
    }

    fn lateral(&self, c: &Cores, e: &Enviar) -> Grid {
        let atual = match &self.pagina {
            Pagina::Pasta(_) => Pagina::Pastas,
            p => p.clone(),
        };
        let botao = |p: Pagina, g: &str, nome: &str| {
            let marcado = atual == p;
            let desenho = icone(g, 20.0);
            let desenho = if marcado {
                desenho.foreground(ThemeBrush::Accent)
            } else {
                desenho
            };
            let rotulo = texto(nome, 11.0).horizontal_alignment(HorizontalAlignment::Center);
            let rotulo = if marcado { rotulo } else { rotulo.foreground(c.fraco) };
            Grid::new().width(64.0).height(60.0).children((
                Border::new()
                    .background(if marcado { c.marcado } else { Color::transparent() })
                    .corner_radius(4.0),
                Border::new()
                    .background(ThemeBrush::Accent)
                    .opacity(if marcado { 1.0 } else { 0.0 })
                    .corner_radius(1.5)
                    .width(3.0)
                    .height(18.0)
                    .horizontal_alignment(HorizontalAlignment::Left)
                    .vertical_alignment(VerticalAlignment::Center),
                Button::new()
                    .style(ButtonStyle::Subtle)
                    .padding(0.0)
                    .horizontal_alignment(HorizontalAlignment::Stretch)
                    .vertical_alignment(VerticalAlignment::Stretch)
                    .automation_name(nome)
                    .on_click(ao(e, Acao::Ir(p)))
                    .content(StackPanel::new().spacing(4.0).children((desenho, rotulo))),
            ))
        };
        let configurar = Button::new()
            .style(ButtonStyle::Subtle)
            .width(64.0)
            .height(60.0)
            .padding(0.0)
            .automation_name("Configurações")
            .on_click(ao(e, Acao::Configurar(true)))
            .content(icone(glifo::AJUSTES, 20.0))
            .tooltip("Configurações");
        let coluna = |v: VerticalAlignment| {
            StackPanel::new()
                .spacing(4.0)
                .margin(Thickness::new(4.0, 4.0, 4.0, 8.0))
                .vertical_alignment(v)
        };
        Grid::new().children((
            coluna(VerticalAlignment::Top).children((
                botao(Pagina::Galeria, glifo::FOTOS, "Galeria"),
                botao(Pagina::Favoritos, glifo::CORACAO, "Favoritos"),
                botao(Pagina::Pastas, glifo::PASTA, "Pastas"),
            )),
            coluna(VerticalAlignment::Bottom).keyed_children([keyed("ajustes", configurar)]),
        ))
    }
}
