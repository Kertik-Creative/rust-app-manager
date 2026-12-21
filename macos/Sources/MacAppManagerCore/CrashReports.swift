import Foundation

public enum CrashReportSource: String, Codable, Sendable {
    case panicHook = "App Crash Hook"
    case macOSDiagnostic = "macOS Crash Log"
}

public struct CrashReportEntry: Identifiable, Equatable, Sendable {
    public let id: String
    public let appId: String
    public let appName: String
    public let version: String
    public let repo: String
    public let timestamp: String
    public let summary: String
    public let fullMarkdown: String
    public let source: CrashReportSource
    public let fileURL: URL
    public let reviewed: Bool

    public init(
        id: String,
        appId: String,
        appName: String,
        version: String,
        repo: String,
        timestamp: String,
        summary: String,
        fullMarkdown: String,
        source: CrashReportSource,
        fileURL: URL,
        reviewed: Bool
    ) {
        self.id = id
        self.appId = appId
        self.appName = appName
        self.version = version
        self.repo = repo
        self.timestamp = timestamp
        self.summary = summary
        self.fullMarkdown = fullMarkdown
        self.source = source
        self.fileURL = fileURL
        self.reviewed = reviewed
    }
}

private struct RawPanicJSON: Decodable {
    let app_id: String
    let app_name: String
    let version: String
    let repo: String
    let timestamp: String
    let os: String?
    let arch: String?
    let thread: String?
    let message: String
    let location: String
    let backtrace: String?
    let reviewed: Bool?
}

public enum CrashReporter {
    public static let watchedApps: [(id: String, name: String, repo: String, tokens: [String])] = [
        ("rustnote", "RustNote", "Kertik-Creative/rustnote", ["rustnote"]),
        ("rust-explorer", "Mac Explorer", "Kertik-Creative/rust-explorer", ["macexplorer", "mac explorer", "rust-explorer"]),
        ("rust-notepad", "Mac Notepad", "Kertik-Creative/rust-notepad", ["macnotepad", "mac notepad", "rust-notepad"]),
        ("rust-snip", "Mac Snip", "Kertik-Creative/rust-snip", ["macsnip", "mac snip", "rust-snip"]),
        ("rust-app-manager", "Mac App Manager", "Kertik-Creative/rust-app-manager", ["macappmanager", "mac app manager", "rust-app-manager"]),
        ("diffmap", "diffmap", "Kertik-Creative/diffmap", ["diffmap"]),
    ]

    public static func sharedCrashDir() -> URL {
        let appSupport = FileManager.default.urls(for: .applicationSupportDirectory, in: .userDomainMask).first
            ?? FileManager.default.homeDirectoryForCurrentUser.appendingPathComponent("Library/Application Support", isDirectory: true)
        return appSupport.appendingPathComponent("KertikCrashReports", isDirectory: true)
    }

    public static func diagnosticReportsDir() -> URL {
        FileManager.default.homeDirectoryForCurrentUser
            .appendingPathComponent("Library/Logs/DiagnosticReports", isDirectory: true)
    }

    public static func redactHome(_ text: String) -> String {
        let home = FileManager.default.homeDirectoryForCurrentUser.path
        guard !home.isEmpty else { return text }
        return text.replacingOccurrences(of: home, with: "~")
    }

    /// Writes a structured crash report for uncaught NSExceptions inside Mac App Manager itself.
    public static func writeExceptionReport(name: String, reason: String, stack: [String], version: String) {
        let dir = sharedCrashDir()
        let fm = FileManager.default
        try? fm.createDirectory(at: dir, withIntermediateDirectories: true)
        let iso = ISO8601DateFormatter().string(from: Date())
        let stamp = iso.replacingOccurrences(of: ":", with: "-")
        let payload: [String: Any] = [
            "app_id": "rust-app-manager",
            "app_name": "Mac App Manager",
            "version": version,
            "repo": "Kertik-Creative/rust-app-manager",
            "timestamp": iso,
            "os": "macos",
            "arch": currentArch(),
            "thread": Thread.isMainThread ? "main" : (Thread.current.name ?? "background"),
            "message": redactHome("\(name): \(reason)"),
            "location": "NSException",
            "backtrace": redactHome(stack.joined(separator: "\n")),
            "reviewed": false,
        ]
        if let data = try? JSONSerialization.data(withJSONObject: payload, options: [.prettyPrinted]) {
            let file = dir.appendingPathComponent("rust-app-manager-\(stamp).json")
            try? data.write(to: file, options: .atomic)
        }
    }

    private static var installedAppVersion: String = "0.4.4"

    public static func installExceptionHandler(version: String) {
        installedAppVersion = version
        NSSetUncaughtExceptionHandler { exception in
            CrashReporter.writeExceptionReport(
                name: exception.name.rawValue,
                reason: exception.reason ?? "Unknown reason",
                stack: exception.callStackSymbols,
                version: CrashReporter.installedAppVersion
            )
        }
    }

    public static func scanAllReports(
        crashDir: URL = sharedCrashDir(),
        diagnosticDir: URL = diagnosticReportsDir()
    ) -> [CrashReportEntry] {
        var results: [CrashReportEntry] = []
        let fm = FileManager.default

        // 1. Structured JSON crash reports written by our apps' panic / exception hooks.
        if let files = try? fm.contentsOfDirectory(at: crashDir, includingPropertiesForKeys: [.contentModificationDateKey], options: [.skipsHiddenFiles]) {
            for url in files where url.pathExtension.lowercased() == "json" {
                if let entry = parsePanicJSONFile(at: url) {
                    results.append(entry)
                }
            }
        }

        // 2. Native macOS DiagnosticReports (.ips / .crash) matching any of our apps.
        if let files = try? fm.contentsOfDirectory(at: diagnosticDir, includingPropertiesForKeys: [.contentModificationDateKey], options: [.skipsHiddenFiles]) {
            for url in files {
                let ext = url.pathExtension.lowercased()
                guard ext == "ips" || ext == "crash" else { continue }
                let lowName = url.lastPathComponent.lowercased()
                guard let matched = watchedApps.first(where: { app in
                    app.tokens.contains { lowName.contains($0) }
                }) else { continue }

                if let entry = parseDiagnosticReport(at: url, matched: matched) {
                    results.append(entry)
                }
            }
        }

        results.sort { $0.timestamp > $1.timestamp }
        return results
    }

    public static func parsePanicJSONFile(at url: URL) -> CrashReportEntry? {
        guard let data = try? Data(contentsOf: url),
              let raw = try? JSONDecoder().decode(RawPanicJSON.self, from: data) else {
            return nil
        }
        let btSnippet = String((raw.backtrace ?? "").prefix(6000))
        let md = """
        ### Crash Report — \(raw.app_name) v\(raw.version)
        - **Time:** \(raw.timestamp)
        - **Platform:** \(raw.os ?? "macos") (\(raw.arch ?? currentArch()))
        - **Thread:** \(raw.thread ?? "unknown")
        - **Location:** `\(raw.location)`
        - **Message:** `\(raw.message)`

        <details><summary>Backtrace</summary>

        ```
        \(btSnippet)
        ```

        </details>
        """
        return CrashReportEntry(
            id: url.path,
            appId: raw.app_id,
            appName: raw.app_name,
            version: raw.version,
            repo: raw.repo,
            timestamp: raw.timestamp,
            summary: "\(raw.message) (\(raw.location))",
            fullMarkdown: redactHome(md),
            source: .panicHook,
            fileURL: url,
            reviewed: raw.reviewed ?? false
        )
    }

    private static func parseDiagnosticReport(
        at url: URL,
        matched: (id: String, name: String, repo: String, tokens: [String])
    ) -> CrashReportEntry? {
        guard let rawText = try? String(contentsOf: url, encoding: .utf8) else {
            return nil
        }
        let attrs = try? FileManager.default.attributesOfItem(atPath: url.path)
        let modDate = (attrs?[.modificationDate] as? Date) ?? Date.distantPast
        let iso = ISO8601DateFormatter().string(from: modDate)

        // Extract concise summary from .ips (JSON after header line) or .crash text.
        var summary = "Native macOS crash report (\(url.lastPathComponent))"
        var version = "unknown"
        if url.pathExtension.lowercased() == "ips" {
            let lines = rawText.split(separator: "\n", maxSplits: 2, omittingEmptySubsequences: true)
            if let bodyLine = lines.dropFirst().first,
               let bodyData = String(bodyLine).data(using: .utf8),
               let json = try? JSONSerialization.jsonObject(with: bodyData) as? [String: Any] {
                if let bundleInfo = json["bundleInfo"] as? [String: Any],
                   let shortVer = bundleInfo["CFBundleShortVersionString"] as? String {
                    version = shortVer
                }
                if let exc = json["exception"] as? [String: Any],
                   let sig = exc["signal"] as? String {
                    let typ = (exc["type"] as? String) ?? "EXC"
                    summary = "\(typ) (\(sig))"
                }
            }
        }
        let redactedBody = redactHome(String(rawText.prefix(5000)))
        let md = """
        ### macOS Crash Log — \(matched.name) v\(version)
        - **File:** `\(url.lastPathComponent)`
        - **Time:** \(iso)
        - **Summary:** \(summary)

        <details><summary>Diagnostic Log Excerpt</summary>

        ```
        \(redactedBody)
        ```

        </details>
        """
        return CrashReportEntry(
            id: url.path,
            appId: matched.id,
            appName: matched.name,
            version: version,
            repo: matched.repo,
            timestamp: iso,
            summary: summary,
            fullMarkdown: md,
            source: .macOSDiagnostic,
            fileURL: url,
            reviewed: false
        )
    }

    public static func githubIssueURL(for entry: CrashReportEntry) -> URL? {
        guard !entry.repo.isEmpty else { return nil }
        var comps = URLComponents(string: "https://github.com/\(entry.repo)/issues/new")
        let title = "[Crash] \(entry.appName) v\(entry.version): \(String(entry.summary.prefix(72)))"
        comps?.queryItems = [
            URLQueryItem(name: "title", value: title),
            URLQueryItem(name: "body", value: String(entry.fullMarkdown.prefix(3500))),
        ]
        return comps?.url
    }

    public static func deleteReport(_ entry: CrashReportEntry) {
        try? FileManager.default.removeItem(at: entry.fileURL)
    }

    private static func currentArch() -> String {
        #if arch(arm64)
        return "arm64"
        #elseif arch(x86_64)
        return "x86_64"
        #else
        return "unknown"
        #endif
    }
}
