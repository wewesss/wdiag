//! Reads Explorer progress tiles (`OperationTileDialog`) through UI Automation: item name,
//! properties text, and the retry and cancel buttons of a blocked tile.

use std::ffi::c_void;

use windows::core::Result;
use windows::Win32::Foundation::HWND;
use windows::Win32::System::Com::{CoCreateInstance, CLSCTX_INPROC_SERVER};
use windows::Win32::System::Variant::VARIANT;
use windows::Win32::UI::Accessibility::{
    CUIAutomation, IUIAutomation, IUIAutomationElement, IUIAutomationInvokePattern,
    TreeScope_Descendants, UIA_AutomationIdPropertyId, UIA_ClassNamePropertyId, UIA_InvokePatternId,
};

pub struct Tile {
    pub title: String,
    pub item: String,
    pub props: String,
    pub desc: String,
    pub retry: Option<IUIAutomationElement>,
    pub cancel: Option<IUIAutomationElement>,
}

impl Tile {
    pub fn locked(&self) -> bool {
        self.retry.is_some()
    }

    pub fn matches(&self, item: &str, props: &str) -> bool {
        self.item == clean_name(item) && self.props == digits(props)
    }
}

pub fn clean_name(raw: &str) -> String {
    raw.chars().filter(|c| !matches!(*c, '\u{200E}' | '\u{200F}' | '\u{202A}'..='\u{202E}')).collect()
}

pub fn digits(s: &str) -> String {
    s.chars().filter(|c| c.is_ascii_digit()).collect()
}

pub struct Uia(IUIAutomation);

impl Uia {
    pub fn new() -> Result<Self> {
        unsafe { Ok(Uia(CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER)?)) }
    }

    fn by_id(&self, el: &IUIAutomationElement, id: &str) -> Option<IUIAutomationElement> {
        unsafe {
            let cond = self.0.CreatePropertyCondition(UIA_AutomationIdPropertyId, &VARIANT::from(id)).ok()?;
            el.FindFirst(TreeScope_Descendants, &cond).ok()
        }
    }

    fn text(&self, el: &IUIAutomationElement, id: &str) -> String {
        self.by_id(el, id)
            .and_then(|e| unsafe { e.CurrentName().ok() })
            .map(|b| b.to_string())
            .unwrap_or_default()
    }

    pub fn tiles(&self, hwnd: isize) -> Result<Vec<Tile>> {
        unsafe {
            let root = self.0.ElementFromHandle(HWND(hwnd as *mut c_void))?;
            let cond = self.0.CreatePropertyCondition(UIA_ClassNamePropertyId, &VARIANT::from("OperationTileDialog"))?;
            let arr = root.FindAll(TreeScope_Descendants, &cond)?;
            let mut out = Vec::new();
            for i in 0..arr.Length()? {
                let t = arr.GetElement(i)?;
                out.push(Tile {
                    title: t.CurrentName().map(|b| b.to_string()).unwrap_or_default(),
                    item: clean_name(&self.text(&t, "eltItemName")),
                    props: digits(&self.text(&t, "eltItemProps")),
                    desc: self.text(&t, "eltInterruptDescription"),
                    retry: self.by_id(&t, "eltInterruptRetryBtn"),
                    cancel: self.by_id(&t, "eltInterruptCancelBtn"),
                });
            }
            Ok(out)
        }
    }
}

pub fn invoke(el: &IUIAutomationElement) -> Result<()> {
    unsafe {
        let p: IUIAutomationInvokePattern = el.GetCurrentPatternAs(UIA_InvokePatternId)?;
        p.Invoke()
    }
}
