//! SharkFotos: as rodas de data e hora do WinUI abertas ao lado de um elemento, sem o botão do `DatePicker`. Os números
//! das interfaces são os de `Microsoft.UI.Xaml.winmd`, que não mudam depois de publicados.

use super::*;
use windows_core::imp::{FactoryCache, IGenericFactory};

trait Picker: Interface + Clone + 'static {
    type Value: Copy + PartialEq + 'static;
    fn create() -> windows_core::Result<Self>;
    fn value(&self) -> windows_core::Result<Self::Value>;
    fn set_value(&self, value: Self::Value) -> windows_core::Result<()>;
}

macro_rules! picker {
    ($class:ident, $name:literal, $interface:ident, $vtable:ident, $iid:literal, $value:ty) => {
        windows_core::imp::define_winrt_interface!($interface, $vtable, $iid);
        #[repr(C)]
        pub struct $vtable {
            pub base__: windows_core::IInspectable_Vtbl,
            before: [usize; 2],
            value: unsafe extern "system" fn(
                *mut core::ffi::c_void,
                *mut $value,
            ) -> windows_core::HRESULT,
            set_value: unsafe extern "system" fn(
                *mut core::ffi::c_void,
                $value,
            ) -> windows_core::HRESULT,
        }
        struct $class;
        impl windows_core::RuntimeName for $class {
            const NAME: &'static str = $name;
        }
        impl Picker for $interface {
            type Value = $value;
            fn create() -> windows_core::Result<Self> {
                static FACTORY: FactoryCache<$class, IGenericFactory> = FactoryCache::new();
                FACTORY.call(|factory| factory.ActivateInstance())
            }
            fn value(&self) -> windows_core::Result<$value> {
                let mut value = <$value>::default();
                // SAFETY: the vtable follows the published metadata.
                unsafe { (Interface::vtable(self).value)(Interface::as_raw(self), &mut value) }
                    .map(|| value)
            }
            fn set_value(&self, value: $value) -> windows_core::Result<()> {
                // SAFETY: the vtable follows the published metadata.
                unsafe { (Interface::vtable(self).set_value)(Interface::as_raw(self), value) }.ok()
            }
        }
    };
}

picker!(
    DatePickerFlyout,
    "Microsoft.UI.Xaml.Controls.DatePickerFlyout",
    IDatePickerFlyout,
    IDatePickerFlyout_Vtbl,
    0xba7ecf3c_edb1_593b_a4ac_c09802eace99,
    DateTime
);
picker!(
    TimePickerFlyout,
    "Microsoft.UI.Xaml.Controls.TimePickerFlyout",
    ITimePickerFlyout,
    ITimePickerFlyout_Vtbl,
    0x479799dc_700a_5a9c_ba0b_9ab2587ed2e8,
    TimeSpan
);

/// `ShowAtAsync` would squeeze the wheels into the width of the target. Accepting is what changes the value, so the
/// value on closing tells whether the user picked another one.
fn show<P: Picker>(
    target: &native::FrameworkElement,
    initial: P::Value,
    completion: &Callback<Result<Option<P::Value>, IntegrationError>>,
) -> windows_core::Result<()> {
    let picker = P::create()?;
    picker.set_value(initial)?;
    let initial = picker.value()?;
    let flyout: native::FlyoutBase = picker.cast()?;
    flyout.SetPlacement(native::FlyoutPlacementMode::Right)?;
    let registration = Rc::new(RefCell::new(None));
    let (kept, completion) = (Rc::clone(&registration), completion.clone());
    let closed = flyout.Closed(local::handler(move |_, _| {
        let result = picker.value().map_err(integration_error);
        completion.call(result.map(|value| (value != initial).then_some(value)));
        // Dropping the registration releases this closure and the picker with it.
        let registration = kept.borrow_mut().take();
        drop(registration);
    }))?;
    registration.replace(Some(closed));
    flyout.ShowAt(target)
}

impl WinUiAdapter {
    pub(super) fn pick_date(
        &self,
        object: ObjectId,
        value: DateTime,
        completion: Callback<Result<Option<DateTime>, IntegrationError>>,
    ) -> Result<(), WinUiError> {
        let target = self.ui_element(object)?.cast()?;
        if let Err(error) = show::<IDatePickerFlyout>(&target, value, &completion) {
            completion.call(Err(integration_error(error)));
        }
        Ok(())
    }

    pub(super) fn pick_time(
        &self,
        object: ObjectId,
        value: TimeSpan,
        completion: Callback<Result<Option<TimeSpan>, IntegrationError>>,
    ) -> Result<(), WinUiError> {
        let target = self.ui_element(object)?.cast()?;
        if let Err(error) = show::<ITimePickerFlyout>(&target, value, &completion) {
            completion.call(Err(integration_error(error)));
        }
        Ok(())
    }
}
