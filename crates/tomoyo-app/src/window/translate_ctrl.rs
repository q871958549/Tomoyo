//! Win32 lossless foreground selection capture helpers (`GetClipboardSequenceNumber` + `SendInput Ctrl+C`)
//! shared by Protocol v3 plugin hotkeys with `capture_selection = true` (`Permission::SelectionRead`).

#[cfg(windows)]
pub(super) fn clipboard_seq_num() -> u32 {
    unsafe { windows::Win32::System::DataExchange::GetClipboardSequenceNumber() }
}

#[cfg(windows)]
pub(super) fn send_ctrl_c_cleanly() {
    crate::super_panel::context_probe::send_ctrl_c_cleanly();
}
