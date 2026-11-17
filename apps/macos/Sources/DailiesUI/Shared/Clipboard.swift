import AppKit

/// Puts `text` on the clipboard, in place of what was there.
func copyToClipboard(_ text: String) {
    NSPasteboard.general.clearContents()
    NSPasteboard.general.setString(text, forType: .string)
}
