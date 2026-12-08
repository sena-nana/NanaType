/// Quick input bar visibility, focus request, and native handle.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum QuickBarState {
    Hidden { hwnd: isize },
    Visible { focus: bool, hwnd: isize },
}

impl Default for QuickBarState {
    fn default() -> Self {
        Self::Hidden { hwnd: 0 }
    }
}

impl QuickBarState {
    pub fn is_visible(self) -> bool {
        matches!(self, Self::Visible { .. })
    }

    pub fn hwnd(self) -> isize {
        match self {
            Self::Hidden { hwnd } | Self::Visible { hwnd, .. } => hwnd,
        }
    }

    pub fn set_hwnd(&mut self, next: isize) {
        match self {
            Self::Hidden { hwnd } | Self::Visible { hwnd, .. } => *hwnd = next,
        }
    }

    pub fn show(&mut self) {
        *self = Self::Visible {
            focus: true,
            hwnd: self.hwnd(),
        };
    }

    pub fn hide(&mut self) {
        *self = Self::Hidden { hwnd: self.hwnd() };
    }

    pub fn take_focus(&mut self) -> bool {
        if let Self::Visible { focus, .. } = self
            && *focus
        {
            *focus = false;
            true
        } else {
            false
        }
    }

    pub fn closed(&mut self) {
        *self = Self::Hidden { hwnd: 0 };
    }
}
