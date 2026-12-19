import AppKit
import Foundation

struct SetupOptions {
    enum Mode { case gui, install, uninstall }
    var mode: Mode = .gui
    var silent = false
    var launchAfterInstall = false
    var waitPid: Int32? = nil
    var targetDir: URL? = nil
}

@main
struct MacAppManagerSetupApp {
    static let appBundleName = "Mac App Manager.app"

    static func main() {
        let opts = parseArgs(Array(CommandLine.arguments.dropFirst()))
        if let pid = opts.waitPid {
            waitForExit(pid: pid, timeoutSeconds: 15)
        }
        do {
            switch opts.mode {
            case .install:
                let dir = opts.targetDir ?? userApplicationsDir()
                let installed = try installApp(to: dir, launch: opts.launchAfterInstall)
                if opts.silent {
                    print("Installed \(appBundleName) to \(installed.path)")
                } else {
                    showAlert("Mac App Manager Installed", "Installed to:\n\(installed.path)")
                }
            case .uninstall:
                let removed = try uninstallApp(from: opts.targetDir)
                if opts.silent {
                    print("Removed \(removed.count) item(s)")
                } else {
                    showAlert("Mac App Manager Uninstalled", "Removed Mac App Manager.")
                }
            case .gui:
                let alert = NSAlert()
                alert.messageText = "Install Mac App Manager"
                alert.informativeText = "Install \(appBundleName) to \(userApplicationsDir().path)?"
                alert.addButton(withTitle: "Install")
                alert.addButton(withTitle: "Cancel")
                if alert.runModal() == .alertFirstButtonReturn {
                    let installed = try installApp(to: userApplicationsDir(), launch: true)
                    showAlert("Installed", "Mac App Manager installed to \(installed.path)")
                }
            }
        } catch {
            fputs("Error: \(error.localizedDescription)\n", stderr)
            if !opts.silent {
                showAlert("Mac App Manager Setup Error", error.localizedDescription)
            }
            exit(1)
        }
    }

    private static func parseArgs(_ args: [String]) -> SetupOptions {
        var opts = SetupOptions()
        var i = 0
        while i < args.count {
            switch args[i] {
            case "--install": opts.mode = .install
            case "--uninstall": opts.mode = .uninstall
            case "--silent": opts.silent = true
            case "--launch": opts.launchAfterInstall = true
            case "--wait-pid" where i + 1 < args.count:
                i += 1
                opts.waitPid = Int32(args[i])
            case "--target-dir" where i + 1 < args.count:
                i += 1
                let expanded = (args[i] as NSString).expandingTildeInPath
                opts.targetDir = URL(fileURLWithPath: expanded, isDirectory: true)
            default: break
            }
            i += 1
        }
        return opts
    }

    private static func waitForExit(pid: Int32, timeoutSeconds: Int) {
        let deadline = Date().addingTimeInterval(TimeInterval(timeoutSeconds))
        while Date() < deadline {
            if kill(pid, 0) != 0 { break }
            Thread.sleep(forTimeInterval: 0.2)
        }
    }

    private static func userApplicationsDir() -> URL {
        FileManager.default.homeDirectoryForCurrentUser.appendingPathComponent("Applications", isDirectory: true)
    }

    private static func installApp(to targetDir: URL, launch: Bool) throws -> URL {
        let fm = FileManager.default
        try fm.createDirectory(at: targetDir, withIntermediateDirectories: true)
        guard let payload = Data(base64Encoded: embeddedAppTarGzBase64, options: [.ignoreUnknownCharacters]) else {
            throw NSError(domain: "Setup", code: 1, userInfo: [NSLocalizedDescriptionKey: "Invalid embedded payload."])
        }
        let work = fm.temporaryDirectory.appendingPathComponent("mac-app-manager-extract-\(UUID().uuidString)", isDirectory: true)
        try fm.createDirectory(at: work, withIntermediateDirectories: true)
        defer { try? fm.removeItem(at: work) }

        let tarURL = work.appendingPathComponent("app.tar.gz")
        try payload.write(to: tarURL)
        let proc = Process()
        proc.executableURL = URL(fileURLWithPath: "/usr/bin/tar")
        proc.arguments = ["-xzf", tarURL.path, "-C", work.path]
        try proc.run()
        proc.waitUntilExit()
        guard proc.terminationStatus == 0 else {
            throw NSError(domain: "Setup", code: 2, userInfo: [NSLocalizedDescriptionKey: "Failed to unpack app archive."])
        }

        let sourceApp = work.appendingPathComponent(appBundleName, isDirectory: true)
        let destApp = targetDir.appendingPathComponent(appBundleName, isDirectory: true)
        if fm.fileExists(atPath: destApp.path) {
            try fm.removeItem(at: destApp)
        }
        try fm.moveItem(at: sourceApp, to: destApp)
        if launch {
            NSWorkspace.shared.openApplication(at: destApp, configuration: .init(), completionHandler: nil)
        }
        return destApp
    }

    private static func uninstallApp(from targetDir: URL?) throws -> [URL] {
        let fm = FileManager.default
        let dirs = targetDir.map { [$0] } ?? [userApplicationsDir(), URL(fileURLWithPath: "/Applications", isDirectory: true)]
        var removed: [URL] = []
        for dir in dirs {
            let appURL = dir.appendingPathComponent(appBundleName, isDirectory: true)
            if fm.fileExists(atPath: appURL.path) {
                try fm.trashItem(at: appURL, resultingItemURL: nil)
                removed.append(appURL)
            }
        }
        return removed
    }

    private static func showAlert(_ title: String, _ message: String) {
        let alert = NSAlert()
        alert.messageText = title
        alert.informativeText = message
        alert.runModal()
    }
}
