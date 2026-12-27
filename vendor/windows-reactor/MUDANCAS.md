# Mudanças no windows-reactor 0.101.0

O Fotos do Windows mostra ícones e atalhos nos menus e abre um menu com botões no botão direito. O WinUI faz isso, mas a
biblioteca não dava acesso. O que mudou em `src`:

- `MenuItem::item(..)` ganhou `.icon(..)` e `.shortcut("Ctrl+S")`, e `MenuItem::submenu(..)`, `.icon(..)`. O atalho é só
  o texto: quem trata a tecla é o app.
- `MenuItem::item(..)` também ganhou `.detail(..)`, uma segunda linha menor.
- `ElementRef` ganhou `request_pick_date(..)` e `request_pick_time(..)`, que abrem as rodas de data e hora do WinUI
  ao lado do elemento (`native/winui/pickers.rs`).
- `CommandBarCommand` ganhou `button_with_icon(..)`, `.shortcut(..)` e `.submenu(..)`. Os cliques do submenu chegam no
  mesmo aviso do menu.
- `.command_bar_flyout(..)` também vale em `DropDownButton` e em `Border`; na `Border`, abre com o botão direito.
- `Menu` ganhou `.placement(..)`, e `CommandBarFlyout`, `.placement(..)` e `.always_expanded(largura)`.
- `native/bindings.rs` ganhou os métodos do WinUI que faltavam para isso.
- Sem `src/tests`.

Ao atualizar a biblioteca, compare com a versão original para refazer estas mudanças.
