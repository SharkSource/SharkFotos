//! Fluent Design: medidas, letras, ícones e as cores dos recursos do WinUI 3, como no SharkTV.
//! A cor de destaque e o tema claro ou escuro vêm do Windows.

use windows_reactor::*;

pub const LEGENDA: f64 = 12.0;
pub const CORPO: f64 = 14.0;
pub const SUBTITULO: f64 = 20.0;
pub const TITULO: f64 = 28.0;
/// Distância do conteúdo até a borda da página.
pub const MARGEM: f64 = 36.0;
pub const LATERAL: f64 = 72.0;
pub const CANTO: f64 = 8.0;

#[derive(Clone, Copy, PartialEq)]
pub struct Cores {
    /// TextFillColorSecondary.
    pub fraco: Color,
    /// LayerFillColorDefault.
    pub camada: Color,
    /// SubtleFillColorSecondary.
    pub marcado: Color,
    /// Atrás da foto aberta: SolidBackgroundFillColorBase.
    pub fundo: Color,
    /// Botões por cima da foto.
    pub flutua: Color,
    /// A barra de baixo e os painéis ao lado da foto.
    pub barra: Color,
    /// O alto do painel e os grupos dentro dele.
    pub grupo: Color,
    /// O conteúdo de um grupo aberto.
    pub dentro: Color,
    /// Linhas que separam.
    pub divisa: Color,
}

const ESCURO: Cores = Cores {
    fraco: Color::argb(0xc5, 0xff, 0xff, 0xff),
    camada: Color::argb(0x4c, 0x3a, 0x3a, 0x3a),
    marcado: Color::argb(0x0f, 0xff, 0xff, 0xff),
    fundo: Color::rgb(0x20, 0x20, 0x20),
    flutua: Color::argb(0xe6, 0x2c, 0x2c, 0x2c),
    barra: Color::rgb(0x27, 0x27, 0x27),
    grupo: Color::rgb(0x32, 0x32, 0x32),
    dentro: Color::rgb(0x2e, 0x2e, 0x2e),
    divisa: Color::rgb(0x3a, 0x3a, 0x3a),
};
const CLARO: Cores = Cores {
    fraco: Color::argb(0x9e, 0x00, 0x00, 0x00),
    camada: Color::argb(0x80, 0xff, 0xff, 0xff),
    marcado: Color::argb(0x0a, 0x00, 0x00, 0x00),
    fundo: Color::rgb(0xf3, 0xf3, 0xf3),
    flutua: Color::argb(0xe6, 0xfc, 0xfc, 0xfc),
    barra: Color::rgb(0xf9, 0xf9, 0xf9),
    grupo: Color::rgb(0xff, 0xff, 0xff),
    dentro: Color::rgb(0xfc, 0xfc, 0xfc),
    divisa: Color::rgb(0xe5, 0xe5, 0xe5),
};

pub fn cores(e: ColorScheme) -> Cores {
    match e {
        ColorScheme::Light => CLARO,
        _ => ESCURO,
    }
}

pub const BRANCO: Color = Color::rgb(0xff, 0xff, 0xff);
/// Sobre as fotos, igual nos dois temas para o que é branco ser legível.
pub const VEU: Color = Color::argb(0x99, 0x10, 0x10, 0x10);

/// Glifos da Segoe Fluent Icons.
pub mod glifo {
    pub use crate::ui::tracado::*;
    pub const FOTOS: &str = "\u{E91B}";
    pub const CORACAO: &str = "\u{EB51}";
    pub const CORACAO_CHEIO: &str = "\u{EB52}";
    pub const PASTA: &str = "\u{E8B7}";
    pub const AJUSTES: &str = "\u{E713}";
    pub const ESQUERDA: &str = "\u{EDD9}";
    pub const DIREITA: &str = "\u{EDDA}";
    pub const BAIXO: &str = "\u{E70D}";
    pub const CIMA: &str = "\u{E70E}";
    pub const SALVAR: &str = "\u{E74E}";
    pub const SALVAR_COMO: &str = "\u{E792}";
    pub const GRADE: &str = "\u{F0E2}";
    pub const ABRIR_LOCAL: &str = "\u{E8DA}";
    pub const ELO: &str = "\u{E71B}";
    pub const CLARO: &str = "\u{E793}";
    pub const CONTA_GOTAS: &str = "\u{EF3C}";
    pub const TERMOMETRO: &str = "\u{E9CA}";
    pub const GOTA: &str = "\u{EB42}";
    pub const RODA: &str = "\u{E962}";
    pub const BLOQUEIO: &str = "\u{EE3F}";
    pub const MONITOR: &str = "\u{E7F4}";
    pub const ABRIR: &str = "\u{E8E5}";
    pub const EDITAR: &str = "\u{E70F}";
    pub const GIRAR: &str = "\u{E7AD}";
    pub const RECORTAR: &str = "\u{E7A8}";
    pub const LUZ: &str = "\u{E706}";
    pub const COR: &str = "\u{E790}";
    pub const PINCEL: &str = "\u{E771}";
    pub const DESFAZER: &str = "\u{E7A7}";
    pub const REFAZER: &str = "\u{E7A6}";
    pub const CANETA: &str = "\u{EE56}";
    pub const BORRACHA: &str = "\u{ED60}";
    pub const IMPRIMIR: &str = "\u{E749}";
    pub const APAGAR: &str = "\u{E74D}";
    pub const INFO: &str = "\u{E946}";
    pub const ATUALIZAR: &str = "\u{E895}";
    pub const INFO_CHEIO: &str = "\u{F167}";
    pub const MAIS: &str = "\u{E712}";
    pub const CHEIA: &str = "\u{E740}";
    pub const APRESENTAR: &str = "\u{E786}";
    pub const APROXIMAR: &str = "\u{E8A3}";
    pub const AFASTAR: &str = "\u{E71F}";
    pub const AJUSTAR: &str = "\u{E9A6}";
    pub const COPIAR: &str = "\u{E8C8}";
    pub const VISTO: &str = "\u{E73E}";
    pub const FECHAR: &str = "\u{E711}";
    pub const SELECIONAR: &str = "\u{E762}";
    pub const TAMANHO: &str = "\u{ECA5}";
    pub const SOMAR: &str = "\u{E710}";
    pub const QUEBRADA: &str = "\u{E7BA}";
}

pub fn texto(t: impl AsRef<str>, tamanho: f64) -> TextBlock {
    TextBlock::new()
        .text(t)
        .font_family(if tamanho >= SUBTITULO {
            "Segoe UI Variable Display"
        } else if tamanho <= LEGENDA {
            "Segoe UI Variable Small"
        } else {
            "Segoe UI Variable Text"
        })
        .font_size(tamanho)
        .vertical_alignment(VerticalAlignment::Center)
}

/// Uma linha, com reticências quando não cabe.
pub fn linha(t: impl AsRef<str>, tamanho: f64) -> TextBlock {
    texto(t, tamanho)
        .text_trimming(TextTrimming::CharacterEllipsis)
        .max_lines(1)
}

pub fn titulo(t: impl AsRef<str>) -> TextBlock {
    linha(t, TITULO)
        .font_weight(FontWeight::SEMI_BOLD)
        .automation_heading_level(AutomationHeadingLevel::Level1)
}

pub fn icone(g: &str, tamanho: f64) -> FontIcon {
    FontIcon::new().glyph(g).font_size(tamanho)
}

/// Um glifo da fonte ou um dos traçados de `tracado`.
pub fn desenho(g: &str, tamanho: f64) -> View {
    if !g.starts_with("F1") {
        return icone(g, tamanho).into();
    }
    let i = PathIcon::new().data(g).width(16.0).height(16.0);
    if tamanho == 16.0 {
        return i.into();
    }
    Viewbox::new().width(tamanho).height(tamanho).content(i).into()
}

/// O mesmo, para os menus.
pub fn no_menu(g: &str) -> Icon {
    if g.starts_with("F1") {
        Icon::path(g)
    } else {
        Icon::font(g)
    }
}

/// Traçados de 16 por 16 com cores próprias.
pub fn colorido(partes: &[(&str, Color)], (l, a): (f64, f64), escala: f64) -> Image {
    let mut s = format!(r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {l} {a}">"#);
    for (d, c) in partes {
        let d = d.trim_start_matches("F1");
        s += &format!(r##"<path fill="#{:02x}{:02x}{:02x}" d="{d}"/>"##, c.r, c.g, c.b);
    }
    s += "</svg>";
    Image::new()
        .source_svg(EncodedImage::new(s.into_bytes()))
        .width(l * escala)
        .height(a * escala)
}

/// Linha em pé entre os botões de uma barra.
pub fn divisoria(c: &Cores, altura: f64) -> Border {
    Border::new()
        .width(1.0)
        .height(altura)
        .background(c.divisa)
        .vertical_alignment(VerticalAlignment::Center)
}

/// Botão discreto só com ícone; `nome` aparece na dica e nos leitores de tela.
pub fn botao_icone(g: &str, nome: &str, ao: Callback<()>) -> View {
    botao_cru(g, nome).on_click(ao).tooltip(nome)
}

/// O mesmo botão, para quem ainda vai pôr um menu ou desligá-lo.
pub fn botao_cru(g: &str, nome: &str) -> Button {
    Button::new()
        .style(ButtonStyle::Subtle)
        .width(40.0)
        .height(36.0)
        .padding(0.0)
        .automation_name(nome)
        .content(desenho(g, 16.0))
}

pub fn rotulado(g: &str, nome: impl AsRef<str>) -> StackPanel {
    StackPanel::new()
        .orientation(Orientation::Horizontal)
        .spacing(8.0)
        .children((
            desenho(g, 16.0),
            TextBlock::new()
                .text(nome)
                .vertical_alignment(VerticalAlignment::Center),
        ))
}

pub fn cartao() -> Border {
    Border::new()
        .background(ThemeBrush::CardBackground)
        .border_brush(ThemeBrush::CardStroke)
        .border_thickness(1.0)
        .corner_radius(CANTO)
}

/// Opção de menu; a escolhida leva uma marca e as outras, o mesmo recuo.
pub fn marcada(nome: &str, sim: bool) -> String {
    format!("{}\u{2002}{nome}", if sim { "✓" } else { "\u{2003}" })
}

/// Página que rola na vertical.
pub fn rolagem(c: impl Into<View>) -> ScrollView {
    ScrollView::new()
        .horizontal_scroll_bar_visibility(ScrollingScrollBarVisibility::Hidden)
        .content(c)
}

/// Mensagem no meio da página, quando não há o que mostrar.
pub fn vazio(g: &str, nome: &str, detalhe: &str, acao: Option<View>) -> View {
    let mut v = vec![
        keyed("icone", icone(g, 48.0).opacity(0.6)),
        keyed(
            "nome",
            texto(nome, SUBTITULO)
                .font_weight(FontWeight::SEMI_BOLD)
                .horizontal_alignment(HorizontalAlignment::Center),
        ),
        keyed(
            "detalhe",
            texto(detalhe, CORPO)
                .opacity(0.75)
                .max_width(480.0)
                .text_wrapping(TextWrapping::Wrap)
                .text_alignment(TextAlignment::Center)
                .horizontal_alignment(HorizontalAlignment::Center),
        ),
    ];
    if let Some(a) = acao {
        v.push(keyed(
            "acao",
            Border::new()
                .margin(Thickness::new(0.0, 8.0, 0.0, 0.0))
                .horizontal_alignment(HorizontalAlignment::Center)
                .content(a),
        ));
    }
    StackPanel::new()
        .spacing(12.0)
        .margin(24.0)
        .horizontal_alignment(HorizontalAlignment::Center)
        .vertical_alignment(VerticalAlignment::Center)
        .keyed_children(v)
        .into()
}
