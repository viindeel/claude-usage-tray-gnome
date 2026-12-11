import AppKit

/// Entry point. Menu bar only: no Dock icon and no main window
/// (LSUIElement is also set in Info.plist).
@main
struct ClaudeUsageTrayApp {
    @MainActor
    static func main() {
        let app = NSApplication.shared
        let delegate = AppDelegate()
        app.delegate = delegate
        app.setActivationPolicy(.accessory)
        app.run()
    }
}
