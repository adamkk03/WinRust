//! The wire contract between the injected hook and the border-fx process. Kept tiny and `repr(C)` so both sides agree
//! byte for byte; border-fx's `inject` module mirrors this exact layout (a unit test there asserts the size).

/// The `COPYDATASTRUCT::dwData` tag that marks one of our frame packets (an arbitrary magic, 'BFxF').
pub const FRAME_TAG: usize = 0x4246_7846;

/// The window class of border-fx's hidden receiver window, found with `FindWindowW`.
pub const RECEIVER_CLASS: &str = "WinRustBorderFXRecv";

/// One window's new frame, sent to border-fx on every move/resize of a hooked window. Screen pixels.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct FramePacket {
    /// The hooked application window (as a u64 so the layout is identical on x86 and x64).
    pub hwnd: u64,
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}

/// The receiver class name as a NUL-terminated UTF-16 vector, for `FindWindowW`.
pub fn receiver_class_w() -> Vec<u16> {
    RECEIVER_CLASS.encode_utf16().chain([0]).collect()
}
