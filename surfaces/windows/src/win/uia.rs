//! 读屏看到的窗口：根下面平铺着每一段字和每一个按钮。
//!
//! 调用由 COM 送到窗口线程上，所以可以直接读窗口的状态；正忙着改状态时一律答「现在没有」。

use windows::Win32::Foundation::HWND;
use windows::Win32::System::Com::SAFEARRAY;
use windows::Win32::System::Ole::{SafeArrayCreateVector, SafeArrayPutElement};
use windows::Win32::System::Variant::{VARIANT, VT_I4};
use windows::Win32::UI::Accessibility::{
    HeadingLevel_None, HeadingLevel2, IInvokeProvider, IInvokeProvider_Impl,
    IRawElementProviderFragment, IRawElementProviderFragment_Impl, IRawElementProviderFragmentRoot,
    IRawElementProviderFragmentRoot_Impl, IRawElementProviderSimple,
    IRawElementProviderSimple_Impl, NavigateDirection, NavigateDirection_FirstChild,
    NavigateDirection_LastChild, NavigateDirection_NextSibling, NavigateDirection_Parent,
    NavigateDirection_PreviousSibling, ProviderOptions, ProviderOptions_ServerSideProvider,
    ProviderOptions_UseComThreading, StructureChangeType_ChildrenInvalidated,
    UIA_AutomationFocusChangedEventId, UIA_AutomationIdPropertyId, UIA_ButtonControlTypeId,
    UIA_ControlTypePropertyId, UIA_E_ELEMENTNOTAVAILABLE, UIA_HasKeyboardFocusPropertyId,
    UIA_HeadingLevelPropertyId, UIA_InvokePatternId, UIA_IsContentElementPropertyId,
    UIA_IsControlElementPropertyId, UIA_IsEnabledPropertyId, UIA_IsKeyboardFocusablePropertyId,
    UIA_IsOffscreenPropertyId, UIA_LiveRegionChangedEventId, UIA_LiveSettingPropertyId,
    UIA_NamePropertyId, UIA_PATTERN_ID, UIA_PROPERTY_ID, UIA_TextControlTypeId, UiaAppendRuntimeId,
    UiaClientsAreListening, UiaHostProviderFromHwnd, UiaRaiseAutomationEvent,
    UiaRaiseStructureChangedEvent, UiaRect,
};
use windows::core::{BSTR, Error, HRESULT, IUnknown, Interface as _, Result, implement};

use gleanit_window::page::{Id, Look};

use super::layout::{Item, Shape};
use super::window::{State, focus, press_later, with_state};

const POLITE: i32 = 1;

fn gone() -> Error {
    Error::from_hresult(HRESULT(UIA_E_ELEMENTNOTAVAILABLE.cast_signed()))
}

/// 按钮重画前后认得是同一个；一般的字按位置认。
#[derive(Clone, PartialEq)]
enum Key {
    Id(Id),
    At(usize),
}

impl Key {
    fn of(items: &[Item], index: usize) -> Option<Self> {
        let item = items.get(index)?;
        // 线和还没有话的那一行，读屏不必停。
        if item.name.is_empty() {
            return None;
        }
        Some(item.id.clone().map_or(Self::At(index), Self::Id))
    }

    fn find(&self, items: &[Item]) -> Option<usize> {
        match self {
            Self::At(index) => (*index < items.len()).then_some(*index),
            Self::Id(id) => items.iter().position(|item| item.id.as_ref() == Some(id)),
        }
    }

    /// 稳定的编号：按钮用名字的摘要，字用位置。
    fn number(&self) -> i32 {
        match self {
            Self::At(index) => i32::try_from(*index).unwrap_or(i32::MAX),
            Self::Id(id) => {
                let hash = format!("{id:?}")
                    .bytes()
                    .fold(0x811C_9DC5_u32, |hash, byte| {
                        (hash ^ u32::from(byte)).wrapping_mul(0x0100_0193)
                    });
                (hash | 0x4000_0000).cast_signed()
            }
        }
    }
}

fn automation_id(id: &Id) -> String {
    match id {
        Id::Theme => String::from("theme"),
        Id::Console => String::from("console"),
        Id::Product(product, act) => format!("product-{product}-{act:?}").to_lowercase(),
        Id::Code(product) => format!("code-{product}"),
        Id::Sent => String::from("sent"),
        Id::SentText => String::from("sent-text"),
    }
}

fn neighbour(items: &[Item], mut indexes: impl Iterator<Item = usize>) -> Option<Key> {
    indexes.find_map(|index| Key::of(items, index))
}

#[implement(
    IRawElementProviderSimple,
    IRawElementProviderFragment,
    IRawElementProviderFragmentRoot
)]
struct Root(HWND);

#[implement(
    IRawElementProviderSimple,
    IRawElementProviderFragment,
    IInvokeProvider
)]
struct Element(HWND, Key);

pub fn root(window: HWND) -> IRawElementProviderSimple {
    Root(window).into()
}

fn element(window: HWND, key: Option<Key>) -> Result<IRawElementProviderFragment> {
    key.map(|key| Element(window, key).into())
        .ok_or_else(Error::empty)
}

fn read<T>(work: impl FnOnce(&State) -> T) -> Result<T> {
    with_state(|state| work(state)).ok_or_else(gone)
}

fn options() -> ProviderOptions {
    ProviderOptions_ServerSideProvider | ProviderOptions_UseComThreading
}

impl IRawElementProviderSimple_Impl for Root_Impl {
    fn ProviderOptions(&self) -> Result<ProviderOptions> {
        Ok(options())
    }

    fn GetPatternProvider(&self, _pattern: UIA_PATTERN_ID) -> Result<IUnknown> {
        Err(Error::empty())
    }

    fn GetPropertyValue(&self, _property: UIA_PROPERTY_ID) -> Result<VARIANT> {
        Ok(VARIANT::default())
    }

    fn HostRawElementProvider(&self) -> Result<IRawElementProviderSimple> {
        // SAFETY: 自己的窗口句柄。
        unsafe { UiaHostProviderFromHwnd(self.0) }
    }
}

impl IRawElementProviderFragment_Impl for Root_Impl {
    #[allow(non_upper_case_globals, reason = "系统的常量名")]
    fn Navigate(&self, direction: NavigateDirection) -> Result<IRawElementProviderFragment> {
        let key = read(|state| {
            let items = &state.items;
            match direction {
                NavigateDirection_FirstChild => neighbour(items, 0..items.len()),
                NavigateDirection_LastChild => neighbour(items, (0..items.len()).rev()),
                _ => None,
            }
        })?;
        element(self.0, key)
    }

    fn GetRuntimeId(&self) -> Result<*mut SAFEARRAY> {
        Ok(std::ptr::null_mut())
    }

    fn BoundingRectangle(&self) -> Result<UiaRect> {
        Ok(UiaRect::default())
    }

    fn GetEmbeddedFragmentRoots(&self) -> Result<*mut SAFEARRAY> {
        Ok(std::ptr::null_mut())
    }

    fn SetFocus(&self) -> Result<()> {
        Ok(())
    }

    fn FragmentRoot(&self) -> Result<IRawElementProviderFragmentRoot> {
        Ok(Root(self.0).into())
    }
}

impl IRawElementProviderFragmentRoot_Impl for Root_Impl {
    fn ElementProviderFromPoint(&self, x: f64, y: f64) -> Result<IRawElementProviderFragment> {
        let key = read(|state| {
            let (x, y) = state.page_point(x as f32, y as f32);
            let index = state.items.iter().position(|item| item.frame.holds(x, y))?;
            Key::of(&state.items, index)
        })?;
        element(self.0, key)
    }

    fn GetFocus(&self) -> Result<IRawElementProviderFragment> {
        element(self.0, read(|state| state.focus.clone().map(Key::Id))?)
    }
}

impl Element_Impl {
    fn with<T>(&self, work: impl FnOnce(&State, usize, &Item) -> T) -> Result<T> {
        read(|state| {
            let index = self.1.find(&state.items)?;
            Some(work(state, index, state.items.get(index)?))
        })?
        .ok_or_else(gone)
    }
}

impl IRawElementProviderSimple_Impl for Element_Impl {
    fn ProviderOptions(&self) -> Result<ProviderOptions> {
        Ok(options())
    }

    fn GetPatternProvider(&self, pattern: UIA_PATTERN_ID) -> Result<IUnknown> {
        if pattern == UIA_InvokePatternId && self.with(|_, _, item| item.is_button())? {
            let invoke: IInvokeProvider = Element(self.0, self.1.clone()).into();
            return invoke.cast();
        }
        Err(Error::empty())
    }

    #[allow(non_upper_case_globals, reason = "系统的常量名")]
    fn GetPropertyValue(&self, property: UIA_PROPERTY_ID) -> Result<VARIANT> {
        self.with(|state, _, item| match property {
            UIA_NamePropertyId => VARIANT::from(BSTR::from(item.name.as_str())),
            UIA_ControlTypePropertyId => VARIANT::from(if item.is_button() {
                UIA_ButtonControlTypeId.0
            } else {
                UIA_TextControlTypeId.0
            }),
            UIA_AutomationIdPropertyId => item
                .id
                .as_ref()
                .map(|id| VARIANT::from(BSTR::from(automation_id(id))))
                .unwrap_or_default(),
            UIA_IsEnabledPropertyId
            | UIA_IsControlElementPropertyId
            | UIA_IsContentElementPropertyId => VARIANT::from(true),
            UIA_IsKeyboardFocusablePropertyId => VARIANT::from(item.id.is_some()),
            UIA_HasKeyboardFocusPropertyId => {
                VARIANT::from(item.id.is_some() && item.id == state.focus)
            }
            UIA_IsOffscreenPropertyId => VARIANT::from(!state.on_screen(item.frame)),
            UIA_HeadingLevelPropertyId => {
                let heading = matches!(item.shape, Shape::Text(_, Look::Heading));
                VARIANT::from(if heading {
                    HeadingLevel2.0
                } else {
                    HeadingLevel_None.0
                })
            }
            UIA_LiveSettingPropertyId if item.live => VARIANT::from(POLITE),
            _ => VARIANT::default(),
        })
    }

    fn HostRawElementProvider(&self) -> Result<IRawElementProviderSimple> {
        Err(Error::empty())
    }
}

impl IRawElementProviderFragment_Impl for Element_Impl {
    #[allow(non_upper_case_globals, reason = "系统的常量名")]
    fn Navigate(&self, direction: NavigateDirection) -> Result<IRawElementProviderFragment> {
        if direction == NavigateDirection_Parent {
            return Ok(Root(self.0).into());
        }
        let key = self.with(|state, index, _| {
            let items = &state.items;
            match direction {
                NavigateDirection_NextSibling => neighbour(items, index + 1..items.len()),
                NavigateDirection_PreviousSibling => neighbour(items, (0..index).rev()),
                _ => None,
            }
        })?;
        element(self.0, key)
    }

    fn GetRuntimeId(&self) -> Result<*mut SAFEARRAY> {
        let parts = [UiaAppendRuntimeId.cast_signed(), self.1.number()];
        // SAFETY: 两个元素的 i32 数组，逐个写进去；交出去以后由调用方释放。
        unsafe {
            let array = SafeArrayCreateVector(VT_I4, 0, 2);
            for (index, part) in (0_i32..).zip(&parts) {
                SafeArrayPutElement(array, &raw const index, std::ptr::from_ref(part).cast())?;
            }
            Ok(array)
        }
    }

    fn BoundingRectangle(&self) -> Result<UiaRect> {
        self.with(|state, _, item| {
            let (left, top, width, height) = state.screen_box(item.frame);
            UiaRect {
                left,
                top,
                width,
                height,
            }
        })
    }

    fn GetEmbeddedFragmentRoots(&self) -> Result<*mut SAFEARRAY> {
        Ok(std::ptr::null_mut())
    }

    fn SetFocus(&self) -> Result<()> {
        if let Key::Id(id) = &self.1 {
            focus(self.0, id);
        }
        Ok(())
    }

    fn FragmentRoot(&self) -> Result<IRawElementProviderFragmentRoot> {
        Ok(Root(self.0).into())
    }
}

impl IInvokeProvider_Impl for Element_Impl {
    fn Invoke(&self) -> Result<()> {
        if let Key::Id(id) = &self.1 {
            press_later(self.0, id);
        }
        Ok(())
    }
}

/// 告诉读屏焦点到了哪里。
pub fn focus_moved(window: HWND, id: &Id) {
    raise(
        window,
        Key::Id(id.clone()),
        UIA_AutomationFocusChangedEventId,
    );
}

/// 页面换过了；`spoken` 是变了、要说出来的那几段。
pub fn page_changed(window: HWND, spoken: &[usize]) {
    // SAFETY: 不带出参；没有人在听就不发。
    unsafe {
        if !UiaClientsAreListening().as_bool() {
            return;
        }
        let _ = UiaRaiseStructureChangedEvent(
            &root(window),
            StructureChangeType_ChildrenInvalidated,
            std::ptr::null_mut(),
            0,
        );
    }
    for index in spoken {
        raise(window, Key::At(*index), UIA_LiveRegionChangedEventId);
    }
}

fn raise(window: HWND, key: Key, event: windows::Win32::UI::Accessibility::UIA_EVENT_ID) {
    let element: IRawElementProviderSimple = Element(window, key).into();
    // SAFETY: 不带出参；没有人在听就不发。
    unsafe {
        if UiaClientsAreListening().as_bool() {
            let _ = UiaRaiseAutomationEvent(&element, event);
        }
    }
}
