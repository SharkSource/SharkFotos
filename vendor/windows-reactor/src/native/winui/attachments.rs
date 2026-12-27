use super::*;

pub(super) struct NativeMenu {
    pub(super) menu: Menu,
    pub(super) revision: u64,
    pub(super) flyout: Option<native::MenuFlyout>,
    pub(super) _revokers: Vec<windows_core::EventRevoker>,
}

pub(super) struct NativeCommandBarFlyout {
    pub(super) flyout: CommandBarFlyout,
    pub(super) revision: u64,
    native: native::CommandBarFlyout,
    _revokers: Vec<windows_core::EventRevoker>,
    images: Vec<ImageUse>,
}

impl WinUiAdapter {
    pub(super) fn set_tooltip(
        &mut self,
        target: ObjectId,
        tooltip: Option<ObjectId>,
        placement: TooltipPlacement,
    ) -> Result<(), WinUiError> {
        if self.tooltip_owners.contains_key(&target) {
            return Err(WinUiError::StillOwned(target));
        }
        let target_element = self
            .ui_element(target)?
            .cast::<native::DependencyObject>()?;
        let tooltip_element = tooltip
            .map(|tooltip| {
                if tooltip == target || self.kind(tooltip)? != ObjectType::ToolTip {
                    return Err(WinUiError::InvalidObject(tooltip));
                }
                if self.owners.contains_key(&tooltip)
                    || self
                        .tooltip_owners
                        .get(&tooltip)
                        .is_some_and(|owner| *owner != target)
                {
                    return Err(WinUiError::StillOwned(tooltip));
                }
                self.ui_element(tooltip)
            })
            .transpose()?;
        if let Some(tooltip) = &tooltip_element {
            native::ToolTipService::SetToolTip(&target_element, tooltip)?;
        } else {
            native::ToolTipService::SetToolTip(&target_element, None::<&IInspectable>)?;
        }
        native::ToolTipService::SetPlacement(
            &target_element,
            match placement {
                TooltipPlacement::Top => native::PlacementMode::Top,
                TooltipPlacement::Bottom => native::PlacementMode::Bottom,
                TooltipPlacement::Left => native::PlacementMode::Left,
                TooltipPlacement::Right => native::PlacementMode::Right,
                TooltipPlacement::Mouse => native::PlacementMode::Mouse,
            },
        )?;
        if let Some((previous, _)) = self.tooltips.remove(&target) {
            self.tooltip_owners.remove(&previous);
        }
        if let Some(tooltip) = tooltip {
            self.tooltips.insert(target, (tooltip, placement));
            self.tooltip_owners.insert(tooltip, target);
        }
        Ok(())
    }

    pub(super) fn set_flyout(
        &mut self,
        target: ObjectId,
        content: Option<ObjectId>,
        placement: FlyoutPlacement,
    ) -> Result<(), WinUiError> {
        if self.flyout_owners.contains_key(&target) {
            return Err(WinUiError::StillOwned(target));
        }
        let content_element = content
            .map(|content| {
                if content == target
                    || self.owners.contains_key(&content)
                    || self.tooltip_owners.contains_key(&content)
                    || self
                        .flyout_owners
                        .get(&content)
                        .is_some_and(|owner| *owner != target)
                    || self.content_dialog_owners.contains_key(&content)
                {
                    return Err(WinUiError::StillOwned(content));
                }
                self.ui_element(content)
            })
            .transpose()?;
        let handle = self
            .handles
            .get(&target)
            .ok_or(WinUiError::InvalidObject(target))?;
        if let Some(content) = content {
            let flyout = if let Some((flyout, previous, _)) = self.flyouts.get(&target) {
                if *previous != content {
                    flyout.SetContent(None::<&native::UIElement>)?;
                }
                flyout.clone()
            } else {
                let flyout = native::Flyout::new()?;
                match handle {
                    Handle::Generated(GeneratedHandle::Button(control)) => {
                        control.value.SetFlyout(&flyout)?;
                    }
                    Handle::Generated(GeneratedHandle::DropDownButton(control)) => {
                        control
                            .value
                            .cast::<native::IButton>()?
                            .SetFlyout(&flyout)?;
                    }
                    Handle::Generated(GeneratedHandle::SplitButton(control)) => {
                        control.value.SetFlyout(&flyout)?;
                    }
                    _ => return Err(WinUiError::InvalidObject(target)),
                }
                flyout
            };
            flyout.SetContent(content_element.as_ref().unwrap())?;
            flyout
                .cast::<native::IFlyoutBase>()?
                .SetPlacement(native_placement(placement))?;
            if let Some((_, previous, _)) =
                self.flyouts.insert(target, (flyout, content, placement))
            {
                self.flyout_owners.remove(&previous);
            }
            self.flyout_owners.insert(content, target);
        } else {
            if let Some((flyout, previous, _)) = self.flyouts.remove(&target) {
                flyout.SetContent(None::<&native::UIElement>)?;
                self.flyout_owners.remove(&previous);
            }
            match handle {
                Handle::Generated(GeneratedHandle::Button(control)) => {
                    control.value.SetFlyout(None::<&native::FlyoutBase>)?;
                }
                Handle::Generated(GeneratedHandle::DropDownButton(control)) => {
                    control
                        .value
                        .cast::<native::IButton>()?
                        .SetFlyout(None::<&native::FlyoutBase>)?;
                }
                Handle::Generated(GeneratedHandle::SplitButton(control)) => {
                    control.value.SetFlyout(None::<&native::FlyoutBase>)?;
                }
                _ => return Err(WinUiError::InvalidObject(target)),
            }
        }
        Ok(())
    }

    pub(super) fn set_menu(
        &mut self,
        target: ObjectId,
        menu: Option<&Menu>,
        revision: u64,
    ) -> Result<(), WinUiError> {
        let kind = self.kind(target)?;
        if let Some(menu) = menu
            && let Some(current) = self.menus.get_mut(&target)
            && current.revision == revision
        {
            current.menu.clone_from(menu);
            return Ok(());
        }
        if let Some(previous) = self.menus.remove(&target) {
            if let Some(flyout) = &previous.flyout {
                flyout.cast::<native::IFlyoutBase>()?.Hide()?;
            }
            match kind {
                ObjectType::Button | ObjectType::DropDownButton => self
                    .ui_element(target)?
                    .cast::<native::IButton>()?
                    .SetFlyout(None::<&native::FlyoutBase>)?,
                ObjectType::MenuBarItem => {
                    let Some(Handle::Generated(GeneratedHandle::MenuBarItem(item))) =
                        self.handles.get(&target)
                    else {
                        return Err(WinUiError::InvalidObject(target));
                    };
                    let peer = native::FrameworkElementAutomationPeer::CreatePeerForElement(item)?;
                    let provider = peer
                        .GetPattern(native::PatternInterface::ExpandCollapse)?
                        .cast::<native::IExpandCollapseProvider>()?;
                    if provider.ExpandCollapseState()? == native::ExpandCollapseState::Expanded {
                        provider.Collapse()?;
                    }
                    // WinUI's MenuBarItem mirrors item removals, but ignores vector resets.
                    let items = item.Items()?;
                    while items.Size()? != 0 {
                        items.RemoveAtEnd()?;
                    }
                }
                // Clearing restores style-provided flyouts, such as TextBox editing commands.
                _ => self
                    .ui_element(target)?
                    .cast::<native::IDependencyObject>()?
                    .ClearValue(&native::UIElement::ContextFlyoutProperty()?)?,
            }
            drop(previous);
        }
        let Some(menu) = menu else {
            return Ok(());
        };
        let mut revokers = Vec::new();
        let flyout = if kind == ObjectType::MenuBarItem {
            let Some(Handle::Generated(GeneratedHandle::MenuBarItem(item))) =
                self.handles.get(&target)
            else {
                return Err(WinUiError::InvalidObject(target));
            };
            build_menu_items(
                &menu.items,
                &item.Items()?,
                &mut revokers,
                &self.event_queue,
                target,
                revision,
            )?;
            None
        } else {
            let flyout = native::MenuFlyout::new()?;
            build_menu_items(
                &menu.items,
                &flyout.Items()?,
                &mut revokers,
                &self.event_queue,
                target,
                revision,
            )?;
            if let Some(placement) = menu.placement {
                flyout
                    .cast::<native::IFlyoutBase>()?
                    .SetPlacement(native_placement(placement))?;
            }
            let element = self.ui_element(target)?;
            if matches!(kind, ObjectType::Button | ObjectType::DropDownButton) {
                element.cast::<native::IButton>()?.SetFlyout(&flyout)?;
            } else {
                element.SetContextFlyout(&flyout)?;
            }
            Some(flyout)
        };
        self.menus.insert(
            target,
            NativeMenu {
                menu: menu.clone(),
                revision,
                flyout,
                _revokers: revokers,
            },
        );
        Ok(())
    }

    pub(super) fn set_command_bar_flyout(
        &mut self,
        target: ObjectId,
        flyout: Option<&CommandBarFlyout>,
        revision: u64,
    ) -> Result<(), WinUiError> {
        // SharkFotos: fora dos botões, vira o menu do botão direito.
        let kind = self.kind(target)?;
        let is_button = matches!(kind, ObjectType::Button | ObjectType::DropDownButton);
        if !is_button && kind != ObjectType::Border {
            return Err(WinUiError::InvalidObject(target));
        }
        if let Some(flyout) = flyout
            && let Some(current) = self.command_bar_flyouts.get_mut(&target)
            && current.revision == revision
        {
            current.flyout.clone_from(flyout);
            return Ok(());
        }
        if let Some(previous) = self.command_bar_flyouts.remove(&target) {
            previous.native.cast::<native::IFlyoutBase>()?.Hide()?;
            let element = self.ui_element(target)?;
            if is_button {
                element
                    .cast::<native::IButton>()?
                    .SetFlyout(None::<&native::FlyoutBase>)?;
            } else {
                element
                    .cast::<native::IDependencyObject>()?
                    .ClearValue(&native::UIElement::ContextFlyoutProperty()?)?;
            }
            self.released_images
                .extend(previous.images.into_iter().map(ImageUse::release));
        }
        let Some(flyout) = flyout else {
            return Ok(());
        };
        let native = native::CommandBarFlyout::new()?;
        let primary = native.PrimaryCommands()?;
        let secondary = native.SecondaryCommands()?;
        let mut revokers = Vec::new();
        let mut images = Vec::new();
        if let Some(placement) = flyout.placement {
            native
                .cast::<native::IFlyoutBase>()?
                .SetPlacement(native_placement(placement))?;
        }
        if flyout.primary_width.is_some() {
            native
                .cast::<native::ICommandBarFlyout2>()?
                .SetAlwaysExpanded(true)?;
        }
        for command in flyout.primary.iter() {
            let element = self.build_command_bar_element(
                command,
                &mut revokers,
                &mut images,
                target,
                revision,
            )?;
            if let Some(width) = flyout.primary_width {
                element
                    .cast::<native::IFrameworkElement>()?
                    .SetWidth(width)?;
            }
            primary.Append(&element)?;
        }
        for command in flyout.secondary.iter() {
            secondary.Append(&self.build_command_bar_element(
                command,
                &mut revokers,
                &mut images,
                target,
                revision,
            )?)?;
        }
        let element = self.ui_element(target)?;
        if is_button {
            element.cast::<native::IButton>()?.SetFlyout(&native)?;
        } else {
            element.SetContextFlyout(&native)?;
        }
        self.command_bar_flyouts.insert(
            target,
            NativeCommandBarFlyout {
                flyout: flyout.clone(),
                revision,
                native,
                _revokers: revokers,
                images,
            },
        );
        Ok(())
    }

    fn build_command_bar_element(
        &mut self,
        command: &CommandBarCommand,
        revokers: &mut Vec<windows_core::EventRevoker>,
        images: &mut Vec<ImageUse>,
        target: ObjectId,
        revision: u64,
    ) -> Result<native::ICommandBarElement, WinUiError> {
        match command {
            CommandBarCommand::Button {
                key,
                label,
                icon,
                enabled,
                shortcut,
                items,
            } => {
                let button = native::AppBarButton::new()?;
                button.SetLabel(label)?;
                if let Some(shortcut) = shortcut {
                    button.SetKeyboardAcceleratorTextOverride(shortcut)?;
                }
                if let Some(items) = items {
                    let flyout = native::MenuFlyout::new()?;
                    build_menu_items(
                        items,
                        &flyout.Items()?,
                        revokers,
                        &self.event_queue,
                        target,
                        revision,
                    )?;
                    button.cast::<native::IButton>()?.SetFlyout(&flyout)?;
                }
                button.cast::<native::IControl>()?.SetIsEnabled(*enabled)?;
                if let Some(icon) = icon {
                    let image = self.shared_icon_image(icon)?;
                    button.SetIcon(&icon_element(icon, image.as_deref())?)?;
                    images.extend(image);
                }
                if items.is_some() {
                    return Ok(button.cast()?);
                }
                let clicked_key = key.clone();
                let clicked_queue = Rc::clone(&self.event_queue);
                revokers.push(button.cast::<native::IButtonBase>()?.Click(local::handler(
                    move |_, _| {
                        clicked_queue.queue(
                            None,
                            Some(QueuedEvent {
                                object: target,
                                event: EventId::CommandInvoked,
                                handler: QueuedHandler::Presentation {
                                    revision,
                                    key: clicked_key.clone(),
                                },
                            }),
                        );
                    },
                ))?);
                Ok(button.cast()?)
            }
            CommandBarCommand::Separator { .. } => Ok(native::AppBarSeparator::new()?.cast()?),
        }
    }
}

fn native_placement(placement: FlyoutPlacement) -> native::FlyoutPlacementMode {
    match placement {
                    FlyoutPlacement::Top => native::FlyoutPlacementMode::Top,
                    FlyoutPlacement::Bottom => native::FlyoutPlacementMode::Bottom,
                    FlyoutPlacement::Left => native::FlyoutPlacementMode::Left,
                    FlyoutPlacement::Right => native::FlyoutPlacementMode::Right,
                    FlyoutPlacement::Full => native::FlyoutPlacementMode::Full,
                    FlyoutPlacement::TopEdgeAlignedLeft => {
                        native::FlyoutPlacementMode::TopEdgeAlignedLeft
                    }
                    FlyoutPlacement::TopEdgeAlignedRight => {
                        native::FlyoutPlacementMode::TopEdgeAlignedRight
                    }
                    FlyoutPlacement::BottomEdgeAlignedLeft => {
                        native::FlyoutPlacementMode::BottomEdgeAlignedLeft
                    }
                    FlyoutPlacement::BottomEdgeAlignedRight => {
                        native::FlyoutPlacementMode::BottomEdgeAlignedRight
                    }
                    FlyoutPlacement::LeftEdgeAlignedTop => {
                        native::FlyoutPlacementMode::LeftEdgeAlignedTop
                    }
                    FlyoutPlacement::LeftEdgeAlignedBottom => {
                        native::FlyoutPlacementMode::LeftEdgeAlignedBottom
                    }
                    FlyoutPlacement::RightEdgeAlignedTop => {
                        native::FlyoutPlacementMode::RightEdgeAlignedTop
                    }
                    FlyoutPlacement::RightEdgeAlignedBottom => {
                        native::FlyoutPlacementMode::RightEdgeAlignedBottom
                    }
                    FlyoutPlacement::Auto => native::FlyoutPlacementMode::Auto,
    }
}

/// SharkFotos: o item comum do WinUI, com uma segunda linha embaixo do nome.
fn two_line_item_style(detail: &str) -> Result<native::Style, WinUiError> {
    let detail = detail
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('"', "&quot;");
    let state = |name: &str, back: &str, text: &str| {
        format!(
            r#"<VisualState x:Name="{name}"><VisualState.Setters>
            <Setter Target="Root.Background" Value="{{ThemeResource MenuFlyoutItemBackground{back}}}"/>
            <Setter Target="Label.Foreground" Value="{{ThemeResource MenuFlyoutItemForeground{text}}}"/>
            </VisualState.Setters></VisualState>"#
        )
    };
    let states = [
        state("PointerOver", "PointerOver", "PointerOver"),
        state("Pressed", "Pressed", "Pressed"),
        state("Disabled", "Disabled", "Disabled"),
    ]
    .concat();
    let xaml = format!(
        r#"<Style xmlns="http://schemas.microsoft.com/winfx/2006/xaml/presentation"
        xmlns:x="http://schemas.microsoft.com/winfx/2006/xaml" TargetType="MenuFlyoutItem">
        <Setter Property="UseSystemFocusVisuals" Value="True"/>
        <Setter Property="Template"><Setter.Value><ControlTemplate TargetType="MenuFlyoutItem">
        <Grid x:Name="Root" MinWidth="268" Padding="11,8,11,9" Margin="4,2,4,2" CornerRadius="4"
            Background="{{ThemeResource MenuFlyoutItemBackground}}">
        <VisualStateManager.VisualStateGroups><VisualStateGroup x:Name="CommonStates">
        <VisualState x:Name="Normal"/>{states}</VisualStateGroup></VisualStateManager.VisualStateGroups>
        <Viewbox Width="16" Height="16" HorizontalAlignment="Left" VerticalAlignment="Center">
        <ContentPresenter Content="{{TemplateBinding Icon}}"/></Viewbox>
        <StackPanel Margin="28,0,0,0">
        <TextBlock x:Name="Label" Text="{{TemplateBinding Text}}" FontSize="14"
            Foreground="{{ThemeResource MenuFlyoutItemForeground}}"/>
        <TextBlock Text="{detail}" FontSize="12" Foreground="{{ThemeResource TextFillColorSecondaryBrush}}"/>
        </StackPanel></Grid></ControlTemplate></Setter.Value></Setter></Style>"#
    );
    Ok(native::XamlReader::Load(&xaml)?.cast()?)
}

fn build_menu_items(
    items: &[MenuItem],
    output: &IVector<native::MenuFlyoutItemBase>,
    revokers: &mut Vec<windows_core::EventRevoker>,
    event_queue: &Rc<NativeEventQueue>,
    target: ObjectId,
    revision: u64,
) -> Result<(), WinUiError> {
    for entry in items {
        let item: native::MenuFlyoutItemBase = match entry {
            MenuItem::Item {
                key,
                label,
                enabled,
                icon,
                shortcut,
                detail,
            } => {
                let item = native::MenuFlyoutItem::new()?;
                item.SetText(label)?;
                if let Some(detail) = detail {
                    item.cast::<native::IFrameworkElement>()?
                        .SetStyle(&two_line_item_style(detail)?)?;
                }
                if let Some(icon) = icon {
                    item.SetIcon(&icon_element(icon, None)?)?;
                }
                if let Some(shortcut) = shortcut {
                    item.SetKeyboardAcceleratorTextOverride(shortcut)?;
                }
                item.cast::<native::IControl>()?.SetIsEnabled(*enabled)?;
                let clicked_key = key.clone();
                let clicked_queue = Rc::clone(event_queue);
                revokers.push(item.Click(local::handler(move |_, _| {
                    clicked_queue.queue(
                        None,
                        Some(QueuedEvent {
                            object: target,
                            event: EventId::MenuItemInvoked,
                            handler: QueuedHandler::Presentation {
                                revision,
                                key: clicked_key.clone(),
                            },
                        }),
                    );
                }))?);
                item.cast()?
            }
            MenuItem::Separator { .. } => native::MenuFlyoutSeparator::new()?.cast()?,
            MenuItem::Submenu {
                label, items, icon, ..
            } => {
                let item = native::MenuFlyoutSubItem::new()?;
                item.SetText(label)?;
                if let Some(icon) = icon {
                    item.SetIcon(&icon_element(icon, None)?)?;
                }
                build_menu_items(
                    items,
                    &item.Items()?,
                    revokers,
                    event_queue,
                    target,
                    revision,
                )?;
                item.cast()?
            }
        };
        output.Append(&item)?;
    }
    Ok(())
}
