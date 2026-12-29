//! As configurações, no desenho das do Fotos.

use super::tema::*;
use super::{Acao, Enviar, Janela, Message, ao};
use nucleo::atualizacao;
use nucleo::dados::Tema;
use windows_reactor::*;

const TEMAS: [(Tema, &str); 3] = [
    (Tema::Sistema, "Usar o do Windows"),
    (Tema::Claro, "Claro"),
    (Tema::Escuro, "Escuro"),
];
const LARGURA: f64 = 956.0;
const SEGUNDOS: [u8; 5] = [3, 5, 8, 15, 30];
const SEGUNDOS_ESCRITOS: [&str; 5] = ["3 segundos", "5 segundos", "8 segundos", "15 segundos", "30 segundos"];

/// Onde começa a coluna, em uma janela desta largura.
pub fn margem(janela: f64) -> f64 {
    ((janela - LARGURA) / 2.0).max(24.0)
}

/// Escolha entre duas ou mais opções escritas.
fn escolha<const N: usize>(
    nome: &str,
    opcoes: [&str; N],
    atual: usize,
    e: &Enviar,
    acao: impl Fn(usize) -> Acao + 'static,
) -> ComboBox {
    ComboBox::new()
        .automation_name(nome)
        .items_source(opcoes)
        .selected_index(atual)
        .on_selection_changed(e.callback(move |i: Option<usize>| match i {
            Some(i) => Message::Acao(acao(i.min(N - 1))),
            None => Message::Nada,
        }))
}

/// Um ajuste: nome, explicação e o controle à direita.
fn opcao(g: &str, nome: &str, detalhe: &str, c: &Cores, controle: impl Into<View>) -> Border {
    cartao()
        .min_height(67.0)
        .corner_radius(4.0)
        .padding(Thickness::new(16.0, 14.0, 16.0, 14.0))
        .content(
            Grid::new()
                .columns([GridLength::Auto, GridLength::STAR, GridLength::Auto])
                .column_spacing(16.0)
                .children((
                    icone(g, 20.0).vertical_alignment(VerticalAlignment::Center),
                    StackPanel::new()
                        .grid_column(1)
                        .vertical_alignment(VerticalAlignment::Center)
                        .children((
                            texto(nome, CORPO),
                            texto(detalhe, LEGENDA)
                                .foreground(c.fraco)
                                .text_wrapping(TextWrapping::Wrap),
                        )),
                    Border::new()
                        .grid_column(2)
                        .vertical_alignment(VerticalAlignment::Center)
                        .content(controle),
                )),
        )
}

fn secao(t: &str) -> TextBlock {
    texto(t, CORPO)
        .font_weight(FontWeight::SEMI_BOLD)
        .margin(Thickness::new(0.0, 20.0, 0.0, 5.0))
        .automation_heading_level(AutomationHeadingLevel::Level2)
}

impl Janela {
    pub(super) fn pagina_de_ajustes(&self, e: &Enviar) -> View {
        let c = cores(self.esquema);
        let tema = TEMAS.iter().position(|t| t.0 == self.dados.tema).unwrap_or(0);
        let segundos = SEGUNDOS.iter().position(|s| *s == self.dados.apresentacao);
        let mut v = vec![
            keyed("s-app", secao("Personalização")),
            keyed(
                "tema",
                opcao(
                    glifo::COR,
                    "Tema do aplicativo",
                    "Selecionar o tema do aplicativo a ser exibido",
                    &c,
                    escolha("Tema do aplicativo", TEMAS.map(|t| t.1), tema, e, |i| {
                        Acao::Tema(TEMAS[i].0)
                    }),
                ),
            ),
            keyed(
                "excluir",
                opcao(
                    glifo::APAGAR,
                    "Solicitar permissão para excluir fotos",
                    "Mostrar uma caixa de diálogo de confirmação ao excluir. Nos dois casos, a foto vai para a Lixeira",
                    &c,
                    ToggleSwitch::new()
                        .is_on(self.dados.confirmar_exclusao)
                        .automation_name("Solicitar permissão para excluir fotos")
                        .on_content("Ativado")
                        .off_content("Desativado")
                        .on_toggled(e.callback(|s: bool| Message::Acao(Acao::ConfirmarExclusao(s)))),
                ),
            ),
            keyed(
                "roda",
                opcao(
                    glifo::RODA,
                    "Botão de Rolagem do Mouse",
                    "Escolha o que a roda do mouse faz com uma foto aberta (Ctrl + roda do mouse sempre amplia ou reduz)",
                    &c,
                    escolha(
                        "Botão de Rolagem do Mouse",
                        ["Ampliar ou reduzir", "Passar de foto"],
                        usize::from(self.dados.roda_passa),
                        e,
                        |i| Acao::RodaPassa(i == 1),
                    ),
                ),
            ),
            keyed(
                "zoom",
                opcao(
                    glifo::FOTOS,
                    "Preferência de zoom",
                    "Escolha como abrir e exibir fotos menores que sua janela",
                    &c,
                    escolha(
                        "Preferência de zoom",
                        ["Exibir em tamanho real", "Ajustar à janela"],
                        usize::from(self.dados.encher),
                        e,
                        |i| Acao::Encher(i == 1),
                    ),
                ),
            ),
            keyed(
                "slides",
                opcao(
                    glifo::APRESENTAR,
                    "Apresentação de slides",
                    "Escolha quanto tempo cada foto fica na tela",
                    &c,
                    escolha(
                        "Apresentação de slides",
                        SEGUNDOS_ESCRITOS,
                        segundos.unwrap_or(1),
                        e,
                        |i| Acao::Apresentacao(SEGUNDOS[i]),
                    ),
                ),
            ),
            keyed("s-pastas", secao("Pastas da galeria")),
        ];
        for p in self.raizes() {
            let nome = p.file_name().unwrap_or(p.as_os_str()).to_string_lossy().into_owned();
            v.push(keyed(
                format!("p-{}", p.display()),
                opcao(
                    glifo::PASTA,
                    &nome,
                    &p.display().to_string(),
                    &c,
                    botao_icone(
                        glifo::FECHAR,
                        &format!("Tirar {nome} da galeria"),
                        ao(e, Acao::TirarPasta(p.clone())),
                    ),
                ),
            ));
        }
        v.push(keyed(
            "somar",
            Button::new()
                .on_click(ao(e, Acao::EscolherPasta))
                .automation_name("Adicionar pasta")
                .content(rotulado(glifo::SOMAR, "Adicionar pasta")),
        ));
        v.push(keyed(
            "nota",
            texto(
                "Tirar uma pasta da galeria não apaga nada: as fotos continuam onde estão.",
                LEGENDA,
            )
            .foreground(c.fraco),
        ));
        v.push(keyed("s-windows", secao("Windows")));
        v.push(keyed(
            "padrao",
            opcao(
                glifo::ABRIR,
                "Abrir as fotos com o SharkFotos",
                "Registra o app para o seu usuário e abre as Configurações do Windows, onde você escolhe os formatos",
                &c,
                Button::new().on_click(ao(e, Acao::Registrar)).content("Escolher"),
            ),
        ));
        v.push(keyed("s-sobre", secao("Sobre")));
        if !atualizacao::da_loja() {
            v.push(keyed(
                "sozinho",
                opcao(
                    glifo::ATUALIZAR,
                    "Atualizar sozinho",
                    atualizacao::explicacao(),
                    &c,
                    ToggleSwitch::new()
                        .is_on(self.dados.atualizar && atualizacao::instalado())
                        .is_enabled(atualizacao::instalado())
                        .automation_name("Atualizar sozinho")
                        .on_content("Ativado")
                        .off_content("Desativado")
                        .on_toggled(e.callback(|s: bool| Message::Acao(Acao::AtualizarSozinho(s)))),
                ),
            ));
        }
        let estado = &self.atualizacao;
        v.push(keyed(
            "sobre",
            opcao(
                glifo::INFO,
                &format!("SharkFotos {}", atualizacao::ATUAL),
                &estado.texto().unwrap_or_else(|| {
                    "Visualizador e galeria de fotos. As suas fotos não saem deste computador".into()
                }),
                &c,
                Button::new()
                    .is_enabled(!estado.ocupado())
                    .on_click(ao(e, Acao::Atualizar))
                    .content(estado.botao()),
            ),
        ));
        let lado = margem(self.tamanho.0);
        rolagem(
            StackPanel::new()
                .spacing(3.0)
                .margin(Thickness::new(lado, 8.0, lado, 32.0))
                .keyed_children(v),
        )
        .into()
    }
}
