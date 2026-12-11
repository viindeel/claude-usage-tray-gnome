import AppKit
import ServiceManagement
import UsageCore

@MainActor
final class AppDelegate: NSObject, NSApplicationDelegate {
    private var statusItem: NSStatusItem!
    private let menu = NSMenu()
    private let client = UsageClient()
    private let statusPoller = ServiceStatusPoller()
    private var timer: Timer?
    private var refreshing = false
    private var usageLines: [String] = ["Loading…"]
    private var statusLines: [String] = ["Claude status: loading…"]

    /// Last real API data and when it was fetched. While it exists, it is shown instead
    /// of an estimate when the API fails (for example, with HTTP 429).
    private var lastGood: (usage: Usage, at: Date)?

    func applicationDidFinishLaunching(_ notification: Notification) {
        statusItem = NSStatusBar.system.statusItem(withLength: NSStatusItem.variableLength)
        statusItem.button?.image = StatusIcon.image(fiveHour: 0, week: 0)
        statusItem.button?.imagePosition = .imageLeft
        statusItem.button?.title = " …"
        menu.autoenablesItems = false
        statusItem.menu = menu
        rebuildMenu()

        statusPoller.start { [weak self] in
            Task { @MainActor in
                await self?.mergeStatusIntoMenu()
            }
        }

        Task { await refresh() }
    }

    // MARK: Refresh

    private func scheduleNext(after seconds: TimeInterval) {
        timer?.invalidate()
        timer = Timer.scheduledTimer(withTimeInterval: seconds, repeats: false) { [weak self] _ in
            Task { @MainActor in await self?.refresh() }
        }
    }

    private func mergeStatusIntoMenu() async {
        let snap = await statusPoller.currentSnapshot()
        statusLines = serviceStatusMenuLines(snap, now: Date())
        rebuildMenu()
    }

    /// Order of preference:
    /// 1. Current API data.
    /// 2. If the API fails, the last real data (marked with its age).
    /// 3. Only if there has never been real data, an estimate from the local logs.
    private func refresh() async {
        guard !refreshing else { return }
        refreshing = true
        defer { refreshing = false }

        let config = Config.loadOrCreate()
        let now = Date()
        let snapshot: Snapshot
        do {
            let usage = try await client.fetch()
            lastGood = (usage, now)
            snapshot = MenuText.fromAPI(usage, now: now, updated: now, error: nil)
        } catch {
            let label = (error as? ApiError)?.label ?? ApiError.network.label
            if let lastGood {
                snapshot = MenuText.fromAPI(lastGood.usage, now: now, updated: lastGood.at, error: label)
            } else {
                let countCache = config.countCacheReads
                let estimate = await Task.detached {
                    LocalEstimate.computeFromDisk(now: now, countCacheReads: countCache)
                }.value
                snapshot = MenuText.fromEstimate(estimate, config: config, now: now, error: label)
            }
        }

        statusItem.button?.image = StatusIcon.image(fiveHour: snapshot.fiveHour, week: snapshot.week)
        statusItem.button?.title = " " + snapshot.title
        usageLines = snapshot.lines
        await mergeStatusIntoMenu()
        scheduleNext(after: config.refreshInterval)
    }

    // MARK: Menu

    private func rebuildMenu() {
        menu.removeAllItems()
        for line in usageLines {
            let item = NSMenuItem(title: line, action: nil, keyEquivalent: "")
            item.isEnabled = false
            menu.addItem(item)
        }
        menu.addItem(.separator())
        let header = NSMenuItem(title: "Claude status", action: nil, keyEquivalent: "")
        header.isEnabled = false
        menu.addItem(header)
        for line in statusLines {
            let item = NSMenuItem(title: line, action: nil, keyEquivalent: "")
            item.isEnabled = false
            menu.addItem(item)
        }
        menu.addItem(.separator())
        menu.addItem(actionItem("Refresh now", #selector(refreshNow), key: "r"))
        menu.addItem(actionItem("Open status page", #selector(openStatusPage), key: ""))
        menu.addItem(actionItem("Edit limits", #selector(editLimits), key: ","))

        let login = actionItem("Open at login", #selector(toggleLogin), key: "")
        login.state = SMAppService.mainApp.status == .enabled ? .on : .off
        menu.addItem(login)

        menu.addItem(.separator())
        menu.addItem(actionItem("Quit", #selector(quit), key: "q"))
    }

    private func actionItem(_ title: String, _ action: Selector, key: String) -> NSMenuItem {
        let item = NSMenuItem(title: title, action: action, keyEquivalent: key)
        item.target = self
        item.isEnabled = true
        return item
    }

    @objc private func refreshNow() {
        Task { await refresh() }
    }

    @objc private func openStatusPage() {
        if let url = URL(string: "https://status.claude.com") {
            NSWorkspace.shared.open(url)
        }
    }

    @objc private func editLimits() {
        _ = Config.loadOrCreate() // make sure the file exists
        let textEdit = URL(fileURLWithPath: "/System/Applications/TextEdit.app")
        NSWorkspace.shared.open([Config.defaultURL], withApplicationAt: textEdit,
                                configuration: NSWorkspace.OpenConfiguration())
    }

    @objc private func toggleLogin() {
        do {
            if SMAppService.mainApp.status == .enabled {
                try SMAppService.mainApp.unregister()
            } else {
                try SMAppService.mainApp.register()
            }
        } catch {
            let alert = NSAlert()
            alert.messageText = "Could not change “Open at login”"
            alert.informativeText = "Run the app from its .app bundle (for example, from /Applications), "
                + "or add it in System Settings → General → Login Items.\n\n\(error.localizedDescription)"
            alert.runModal()
        }
        rebuildMenu()
    }

    @objc private func quit() {
        NSApp.terminate(nil)
    }
}