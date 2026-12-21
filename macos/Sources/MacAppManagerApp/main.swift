import AppKit
import MacAppManagerCore

final class AppDelegate: NSObject, NSApplicationDelegate {
    private let smokeExitMs: Int?
    private var windowController: MainWindowController?

    init(smokeExitMs: Int?) {
        self.smokeExitMs = smokeExitMs
    }

    func applicationDidFinishLaunching(_ notification: Notification) {
        let ver = (Bundle.main.infoDictionary?["CFBundleShortVersionString"] as? String) ?? "0.4.4"
        CrashReporter.installExceptionHandler(version: ver)
        NSApp.mainMenu = buildMainMenu()
        let controller = AppController()
        let wc = MainWindowController(controller: controller)
        self.windowController = wc
        wc.showWindow(nil)
        NSApp.activate(ignoringOtherApps: true)

        if controller.config.checkUpdatesOnLaunch && smokeExitMs == nil {
            controller.startRefresh(force: false)
        }
        if let ms = smokeExitMs {
            DispatchQueue.main.asyncAfter(deadline: .now() + .milliseconds(max(10, ms))) {
                NSApp.terminate(nil)
            }
        }
    }

    func applicationShouldTerminateAfterLastWindowClosed(_ sender: NSApplication) -> Bool {
        true
    }

    @objc private func menuSearch(_ sender: Any?) {
        windowController?.focusSearch()
    }

    @objc private func menuRefresh(_ sender: Any?) {
        windowController?.triggerRefresh()
    }

    private func buildMainMenu() -> NSMenu {
        let mainMenu = NSMenu()
        let appItem = NSMenuItem()
        let appMenu = NSMenu(title: "Mac App Manager")
        appMenu.addItem(withTitle: "About Mac App Manager", action: #selector(NSApplication.orderFrontStandardAboutPanel(_:)), keyEquivalent: "")
        appMenu.addItem(.separator())
        appMenu.addItem(withTitle: "Quit Mac App Manager", action: #selector(NSApplication.terminate(_:)), keyEquivalent: "q")
        appItem.submenu = appMenu
        mainMenu.addItem(appItem)

        let editItem = NSMenuItem()
        let editMenu = NSMenu(title: "Edit")
        editMenu.addItem(withTitle: "Cut", action: #selector(NSText.cut(_:)), keyEquivalent: "x")
        editMenu.addItem(withTitle: "Copy", action: #selector(NSText.copy(_:)), keyEquivalent: "c")
        editMenu.addItem(withTitle: "Paste", action: #selector(NSText.paste(_:)), keyEquivalent: "v")
        editMenu.addItem(withTitle: "Select All", action: #selector(NSResponder.selectAll(_:)), keyEquivalent: "a")
        editMenu.addItem(.separator())
        let findItem = NSMenuItem(title: "Find...", action: #selector(menuSearch(_:)), keyEquivalent: "f")
        findItem.target = self
        editMenu.addItem(findItem)
        editItem.submenu = editMenu
        mainMenu.addItem(editItem)

        let viewItem = NSMenuItem()
        let viewMenu = NSMenu(title: "View")
        let refItem = NSMenuItem(title: "Refresh", action: #selector(menuRefresh(_:)), keyEquivalent: "r")
        refItem.target = self
        viewMenu.addItem(refItem)
        viewItem.submenu = viewMenu
        mainMenu.addItem(viewItem)

        let winItem = NSMenuItem()
        let winMenu = NSMenu(title: "Window")
        winMenu.addItem(withTitle: "Minimize", action: #selector(NSWindow.performMiniaturize(_:)), keyEquivalent: "m")
        winMenu.addItem(withTitle: "Zoom", action: #selector(NSWindow.performZoom(_:)), keyEquivalent: "")
        winItem.submenu = winMenu
        mainMenu.addItem(winItem)

        return mainMenu
    }
}

private func parseSmokeExitMs(_ args: [String]) -> Int? {
    guard let idx = args.firstIndex(of: "--smoke-exit-ms"), idx + 1 < args.count else {
        return nil
    }
    return Int(args[idx + 1])
}

let app = NSApplication.shared
app.setActivationPolicy(.regular)
let delegate = AppDelegate(smokeExitMs: parseSmokeExitMs(CommandLine.arguments))
app.delegate = delegate
app.run()
