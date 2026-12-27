//! As páginas de fotos e de pastas. Só as linhas à vista existem, e cada miniatura é pedida ao aparecer.

use super::tema::*;
use super::{Acao, Enviar, Janela, Message, NaGaleria, Pagina, ao};
use nucleo::acervo::Acervo;
use nucleo::grade::{self, Linha, VAO};
use nucleo::miniaturas::{self, Bytes, Chave, Pedido};
use std::path::Path;
use std::rc::Rc;
use std::sync::Arc;
use windows_reactor::*;

/// Altura das linhas de cada tamanho escolhido.
pub fn altura(tamanho: u8) -> f64 {
    [112.0, 168.0, 232.0, 320.0][usize::from(tamanho.min(3))]
}

/// Um dos tamanhos que o Windows guarda, ou perto dele, com folga pequena para não borrar.
pub fn lado(maior: f64, escala: f64) -> u16 {
    let px = maior * escala;
    [96, 256, 384, 512]
        .into_iter()
        .find(|&l| f64::from(l) * 1.2 >= px)
        .unwrap_or(768)
}

/// Uma miniatura. O pedido é desfeito quando ela sai da tela.
pub struct Miniatura {
    bytes: Option<Bytes>,
    falhou: bool,
    _pedido: Option<Pedido>,
}

/// O arquivo e se a foto aparece inteira, em vez de cobrir todo o espaço.
#[derive(Clone, PartialEq)]
pub struct DaMiniatura(Chave, bool);

impl Component for Miniatura {
    type Input = DaMiniatura;
    type Message = Option<Bytes>;

    fn create(d: &DaMiniatura, context: &ComponentContext<Self>) -> Self {
        let bytes = miniaturas::pronta(&d.0);
        let pedido = bytes.is_none().then(|| {
            let c = context.completion();
            miniaturas::pedir(d.0.clone(), move |b| _ = c.complete(b))
        });
        Self {
            bytes,
            falhou: false,
            _pedido: pedido,
        }
    }

    fn update(&mut self, b: Self::Message, _: &ComponentContext<Self>) {
        self.falhou = b.is_none();
        self.bytes = b;
    }

    fn view(&self, d: &DaMiniatura, context: &mut ViewContext<Self>) -> View {
        match &self.bytes {
            Some(b) => Image::new()
                .source_data(EncodedImage::new(Arc::clone(b)))
                .stretch(if d.1 { Stretch::Uniform } else { Stretch::UniformToFill })
                .horizontal_alignment(HorizontalAlignment::Center)
                .vertical_alignment(VerticalAlignment::Center)
                .on_failed(context.message(None))
                .into(),
            None => icone(if self.falhou { glifo::FOTOS } else { "" }, 24.0)
                .opacity(0.5)
                .into(),
        }
    }
}

/// A chave inclui a data: uma foto editada é outra miniatura.
pub fn miniatura(c: Chave, inteira: bool) -> KeyedView {
    keyed(
        format!("{}|{}|{}", c.caminho.display(), c.modificada, c.lado),
        View::component::<Miniatura>(DaMiniatura(c, inteira)),
    )
}

fn quantas(n: usize) -> String {
    if n == 1 { "1 foto".into() } else { format!("{n} fotos") }
}

impl Janela {
    pub(super) fn pagina_de_fotos(&self, e: &Enviar) -> View {
        let c = cores(self.esquema);
        let corpo = if self.vistos.is_empty() {
            self.sem_fotos(e)
        } else {
            self.grade_de_fotos(e, &c)
        };
        Grid::new()
            .rows([GridLength::Auto, GridLength::STAR])
            .children((
                self.cabecalho(e, &c),
                Grid::new()
                    .grid_row(1)
                    .keyed_children([keyed(if self.vistos.is_empty() { "vazio" } else { "grade" }, corpo)]),
            ))
            .into()
    }

    fn cabecalho(&self, e: &Enviar, c: &Cores) -> Grid {
        let nome = match &self.pagina {
            Pagina::Favoritos => "Favoritos".to_string(),
            Pagina::Pasta(p) => p
                .file_name()
                .map_or_else(|| p.display().to_string(), |n| n.to_string_lossy().into_owned()),
            _ => "Galeria".to_string(),
        };
        let (nome, detalhe) = if self.marcando {
            let n = self.marcadas.len();
            let s = if n == 1 {
                "1 selecionada".into()
            } else {
                format!("{n} selecionadas")
            };
            (s, String::new())
        } else {
            (
                nome,
                if self.vistos.is_empty() {
                    String::new()
                } else {
                    quantas(self.vistos.len())
                },
            )
        };
        let mut botoes = Vec::new();
        if self.marcando {
            let ha = !self.marcadas.is_empty();
            let b = |chave: &'static str, g, nome: &str, a| {
                keyed(
                    chave,
                    botao_cru(g, nome).is_enabled(ha).on_click(ao(e, a)).tooltip(nome),
                )
            };
            botoes.push(b("favoritar", glifo::CORACAO, "Favoritar", Acao::FavoritarMarcadas));
            botoes.push(b("copiar", glifo::COPIAR, "Copiar", Acao::CopiarMarcadas));
            botoes.push(b("excluir", glifo::APAGAR, "Excluir", Acao::ExcluirMarcadas));
            botoes.push(keyed(
                "tudo",
                Button::new()
                    .style(ButtonStyle::Subtle)
                    .on_click(ao(e, Acao::MarcarTudo))
                    .content("Selecionar tudo"),
            ));
            botoes.push(keyed(
                "cancelar",
                Button::new()
                    .on_click(ao(e, Acao::Selecionar(false)))
                    .automation_name("Cancelar")
                    .content(rotulado(glifo::FECHAR, "Cancelar")),
            ));
        } else {
            if !self.vistos.is_empty() {
                botoes.push(keyed(
                    "selecionar",
                    botao_icone(glifo::SELECIONAR, "Selecionar", ao(e, Acao::Selecionar(true))),
                ));
                let mut itens: Vec<MenuItem> = ["Pequenas", "Médias", "Grandes", "Enormes"]
                    .iter()
                    .enumerate()
                    .map(|(i, n)| MenuItem::item(i, marcada(n, usize::from(self.dados.tamanho) == i)))
                    .collect();
                itens.push(MenuItem::separator("linha"));
                itens.push(MenuItem::item(
                    4usize,
                    marcada("Na proporção da foto", !self.dados.quadradas),
                ));
                itens.push(MenuItem::item(5usize, marcada("Quadradas", self.dados.quadradas)));
                botoes.push(keyed(
                    "tamanho",
                    botao_cru(glifo::TAMANHO, "Tamanho e forma das miniaturas").menu(Menu::new(
                        itens,
                        e.callback(|k: Key| {
                            let i = (0..6usize).find(|&i| Key::from(i) == k).unwrap_or(1);
                            Message::Acao(match i {
                                4 | 5 => Acao::Quadradas(i == 5),
                                i => Acao::Tamanho(i as u8),
                            })
                        }),
                    )),
                ));
            }
            botoes.push(keyed(
                "abrir",
                Button::new()
                    .on_click(ao(e, Acao::EscolherArquivo))
                    .automation_name("Abrir foto")
                    .content(rotulado(glifo::ABRIR, "Abrir foto")),
            ));
        }
        Grid::new()
            .margin(Thickness::new(MARGEM, 20.0, MARGEM, 12.0))
            .columns([GridLength::STAR, GridLength::Auto])
            .children((
                StackPanel::new()
                    .orientation(Orientation::Horizontal)
                    .spacing(12.0)
                    .children((
                        titulo(nome),
                        texto(detalhe, CORPO)
                            .foreground(c.fraco)
                            .vertical_alignment(VerticalAlignment::Bottom)
                            .margin(Thickness::new(0.0, 0.0, 0.0, 5.0)),
                    )),
                StackPanel::new()
                    .grid_column(1)
                    .orientation(Orientation::Horizontal)
                    .spacing(4.0)
                    .vertical_alignment(VerticalAlignment::Center)
                    .keyed_children(botoes),
            ))
    }

    fn sem_fotos(&self, e: &Enviar) -> View {
        if !self.busca.trim().is_empty() {
            return vazio(
                glifo::FOTOS,
                "Nada encontrado",
                "Nenhuma foto tem este nome ou está em uma pasta com ele.",
                None,
            );
        }
        if self.lendo && self.acervo.itens.is_empty() {
            return vazio(
                glifo::FOTOS,
                "Procurando as suas fotos",
                "Na primeira vez pode demorar um pouco.",
                None,
            );
        }
        if self.pagina == Pagina::Favoritos {
            let t = "Abra uma foto e toque no coração para ela aparecer aqui.";
            return vazio(glifo::CORACAO, "Nenhuma favorita ainda", t, None);
        }
        vazio(
            glifo::FOTOS,
            "Nenhuma foto aqui",
            "Adicione uma pasta com fotos ou arraste uma foto para esta janela.",
            Some(
                Button::new()
                    .style(ButtonStyle::Accent)
                    .on_click(ao(e, Acao::EscolherPasta))
                    .automation_name("Adicionar pasta")
                    .content(rotulado(glifo::SOMAR, "Adicionar pasta"))
                    .into(),
            ),
        )
    }

    fn grade_de_fotos(&self, e: &Enviar, c: &Cores) -> View {
        let g = Grade {
            acervo: Arc::clone(&self.acervo),
            vistos: Rc::clone(&self.vistos),
            linhas: Rc::clone(&self.linhas),
            marcadas: Rc::clone(&self.marcadas),
            marcando: self.marcando,
            dados: Rc::clone(&self.dados),
            largura: self.largura_da_grade(),
            escala: self.escala,
            cores: *c,
            envio: e.clone(),
        };
        rolagem(
            ItemsRepeater::new()
                .margin(Thickness::new(MARGEM, 0.0, MARGEM, 24.0))
                .virtual_source(VirtualSource::new(
                    self.versao,
                    self.linhas.len(),
                    |i| i,
                    move |i| g.linha(i),
                )),
        )
        .into()
    }

    pub(super) fn pagina_das_pastas(&self, e: &Enviar) -> View {
        let c = cores(self.esquema);
        let pastas = Rc::new(self.acervo.pastas());
        let util = self.largura_da_grade();
        let n = ((util + 16.0) / (216.0 + 16.0)).floor().max(1.0) as usize;
        let largura = (util - 16.0 * (n as f64 - 1.0)) / n as f64;
        let corpo: View = if pastas.is_empty() {
            self.sem_fotos(e)
        } else {
            let (acervo, envio, escala) = (Arc::clone(&self.acervo), e.clone(), self.escala);
            let total = pastas.len();
            rolagem(
                ItemsRepeater::new()
                    .margin(Thickness::new(MARGEM, 0.0, MARGEM, 24.0))
                    .virtual_source(VirtualSource::new(
                        self.versao,
                        total.div_ceil(n),
                        |i| i,
                        move |l| {
                            let cartoes = (l * n..((l + 1) * n).min(total)).map(|i| {
                                let (p, quantas_ha, capa) = &pastas[i];
                                keyed(
                                    i,
                                    cartao_da_pasta(&acervo, p, *quantas_ha, *capa, largura, escala, &c, &envio),
                                )
                            });
                            StackPanel::new()
                                .orientation(Orientation::Horizontal)
                                .spacing(16.0)
                                .margin(Thickness::new(0.0, 0.0, 0.0, 16.0))
                                .keyed_children(cartoes)
                        },
                    )),
            )
            .into()
        };
        Grid::new()
            .rows([GridLength::Auto, GridLength::STAR])
            .children((
                Grid::new()
                    .margin(Thickness::new(MARGEM, 20.0, MARGEM, 12.0))
                    .columns([GridLength::STAR, GridLength::Auto])
                    .children((
                        titulo("Pastas"),
                        Button::new()
                            .grid_column(1)
                            .on_click(ao(e, Acao::EscolherPasta))
                            .automation_name("Adicionar pasta")
                            .content(rotulado(glifo::SOMAR, "Adicionar pasta")),
                    )),
                Border::new().grid_row(1).content(corpo),
            ))
            .into()
    }
}

#[expect(clippy::too_many_arguments)]
fn cartao_da_pasta(
    a: &Acervo,
    p: &Path,
    n: usize,
    capa: usize,
    largura: f64,
    escala: f64,
    c: &Cores,
    e: &Enviar,
) -> View {
    let nome = p.file_name().unwrap_or(p.as_os_str()).to_string_lossy().into_owned();
    let altura = largura * 0.66;
    let chave = Chave {
        caminho: a.caminho(capa),
        modificada: a.itens[capa].modificada,
        lado: lado(largura, escala),
    };
    Button::new()
        .style(ButtonStyle::Subtle)
        .width(largura)
        .padding(0.0)
        .horizontal_content_alignment(HorizontalAlignment::Stretch)
        .automation_name(format!("{nome}, {}", quantas(n)))
        .on_click(ao(e, Acao::Ir(Pagina::Pasta(p.to_path_buf()))))
        .content(
            StackPanel::new().children((
                Grid::new()
                    .height(altura)
                    .background(ThemeBrush::CardBackground)
                    .keyed_children([miniatura(chave, false)]),
                linha(nome, CORPO)
                    .font_weight(FontWeight::SEMI_BOLD)
                    .margin(Thickness::new(8.0, 8.0, 8.0, 0.0)),
                linha(quantas(n), LEGENDA)
                    .foreground(c.fraco)
                    .margin(Thickness::new(8.0, 0.0, 8.0, 8.0)),
            )),
        )
        .tooltip(p.display().to_string())
}

/// Tudo de que uma linha precisa para ser criada quando aparece.
struct Grade {
    acervo: Arc<Acervo>,
    vistos: Rc<Vec<u32>>,
    linhas: Rc<Vec<Linha>>,
    marcadas: Rc<std::collections::HashSet<u32>>,
    marcando: bool,
    dados: Rc<nucleo::dados::Dados>,
    largura: f64,
    escala: f64,
    cores: Cores,
    envio: Enviar,
}

impl Grade {
    fn linha(&self, i: usize) -> View {
        match &self.linhas[i] {
            Linha::Titulo(t, de, n) => self.titulo(t, *de, *n),
            Linha::Fotos(de, ate) => {
                let fotos = &self.vistos[*de as usize..*ate as usize];
                let h = altura(self.dados.tamanho);
                let v = grade::larguras(&self.acervo, fotos, self.largura, h, self.dados.quadradas);
                // A linha cresce junto com as fotos dela, para nenhuma ser cortada.
                let h = if self.dados.quadradas {
                    v[0]
                } else {
                    v[0] / self.acervo.itens[fotos[0] as usize].proporcao()
                };
                StackPanel::new()
                    .orientation(Orientation::Horizontal)
                    .spacing(VAO)
                    .margin(Thickness::new(0.0, 0.0, 0.0, VAO))
                    .keyed_children(
                        fotos
                            .iter()
                            .zip(v)
                            .enumerate()
                            .map(|(n, (&f, l))| keyed(f, self.foto(de + n as u32, f, l, h))),
                    )
                    .into()
            }
        }
    }

    fn titulo(&self, t: &str, de: u32, n: u32) -> View {
        let mut partes = vec![keyed(
            "nome",
            texto(t, 16.0)
                .font_weight(FontWeight::SEMI_BOLD)
                .automation_heading_level(AutomationHeadingLevel::Level2),
        )];
        if self.marcando {
            partes.push(keyed(
                "marcar",
                Button::new()
                    .style(ButtonStyle::Subtle)
                    .on_click(ao(&self.envio, Acao::MarcarGrupo(de, n)))
                    .content("Selecionar mês"),
            ));
        }
        StackPanel::new()
            .orientation(Orientation::Horizontal)
            .spacing(8.0)
            .height(48.0)
            .keyed_children(partes)
            .into()
    }

    fn foto(&self, n: u32, i: u32, l: f64, h: f64) -> View {
        let item = &self.acervo.itens[i as usize];
        let caminho = self.acervo.caminho(i as usize);
        let marcada = self.marcadas.contains(&i);
        let favorita = self.dados.favoritos.contains(&caminho);
        // A miniatura vem na proporção da foto, medida pelo maior lado.
        let maior = if self.dados.quadradas {
            h * item.proporcao().max(1.0 / item.proporcao())
        } else {
            l.max(h)
        };
        let chave = Chave {
            caminho,
            modificada: item.modificada,
            lado: lado(maior, self.escala),
        };
        let mut camadas = vec![miniatura(chave, false)];
        if favorita {
            camadas.push(keyed(
                "favorita",
                icone(glifo::CORACAO_CHEIO, 14.0)
                    .foreground(BRANCO)
                    .margin(8.0)
                    .horizontal_alignment(HorizontalAlignment::Left)
                    .vertical_alignment(VerticalAlignment::Bottom),
            ));
        }
        if self.marcando {
            camadas.push(keyed(
                "contorno",
                Border::new()
                    .border_thickness(if marcada { 3.0 } else { 0.0 })
                    .border_brush(ThemeBrush::Accent),
            ));
            camadas.push(keyed(
                "marca",
                Border::new()
                    .width(22.0)
                    .height(22.0)
                    .margin(8.0)
                    .corner_radius(11.0)
                    .border_brush(BRANCO)
                    .border_thickness(1.5)
                    .background(if marcada {
                        Brush::from(ThemeBrush::Accent)
                    } else {
                        Brush::from(VEU)
                    })
                    .horizontal_alignment(HorizontalAlignment::Right)
                    .vertical_alignment(VerticalAlignment::Top)
                    .content(icone(if marcada { glifo::VISTO } else { "" }, 12.0)),
            ));
        }
        let acoes = [
            ("Abrir", NaGaleria::Abrir),
            (
                if favorita { "Tirar dos favoritos" } else { "Favoritar" },
                NaGaleria::Favoritar,
            ),
            ("Copiar", NaGaleria::Copiar),
            ("Selecionar", NaGaleria::Selecionar),
            ("Mostrar no Explorador", NaGaleria::Mostrar),
            ("Excluir", NaGaleria::Excluir),
        ];
        Border::new()
            .content(
                Button::new()
                    .style(ButtonStyle::Subtle)
                    .width(l)
                    .height(h)
                    .padding(0.0)
                    .horizontal_content_alignment(HorizontalAlignment::Stretch)
                    .vertical_content_alignment(VerticalAlignment::Stretch)
                    .automation_name(&*item.nome)
                    .on_click(ao(&self.envio, Acao::Tocar(n, false)))
                    .content(Grid::new().background(self.cores.marcado).keyed_children(camadas)),
            )
            .menu(Menu::new(
                acoes.iter().enumerate().map(|(i, a)| MenuItem::item(i, a.0)),
                self.envio.callback(move |k: Key| {
                    let i = (0..acoes.len()).find(|&i| Key::from(i) == k);
                    i.map_or(Message::Nada, |i| Message::Acao(Acao::NaGaleria(n, acoes[i].1)))
                }),
            ))
    }
}
