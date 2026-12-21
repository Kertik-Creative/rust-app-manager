import AppKit
import Foundation
import MacAppManagerCore

public enum NavView: String, CaseIterable {
    case allApps = "All Apps"
    case installed = "Installed"
    case updates = "Updates"
    case discover = "Discover"
    case drivers = "Drivers & System"
    case crashes = "Crash Reports"
    case settings = "Settings"
}

public enum AppStatus: Equatable {
    case unknown
    case notInstalled
    case installed(version: String?, unknownVersion: Bool)
    case updateAvailable(installed: String, available: String)
    case queued(JobKind)
    case running(JobKind, label: String, progress: Double?)
    case failed(String)

    public var isInstalled: Bool {
        switch self {
        case .installed, .updateAvailable: return true
        default: return false
        }
    }

    public var hasUpdate: Bool {
        if case .updateAvailable = self { return true }
        return false
    }

    public var isBusy: Bool {
        switch self {
        case .queued, .running: return true
        default: return false
        }
    }
}

public struct AppItem: Identifiable {
    public let id: String
    public var catalog: CatalogApp
    public var isCustom: Bool
    public var status: AppStatus = .unknown
    public var installedBundle: InstalledBundle? = nil
    public var latestRelease: ReleaseInfo? = nil
}

public final class AppController {
    public let paths = ManagerPaths.resolve()
    public var config: AppConfig
    public var catalog: Catalog
    public var items: [AppItem] = []
    public var queue = JobQueue()
    public var logs: [String] = []
    public var isRefreshing = false
    public var brewPath: String? = nil
    public var portPath: String? = nil
    public var cargoPath: String? = nil
    public var bannerMessage: String? = nil
    public var brewSearchResults: [BrewPackage] = []
    public var brewSearching = false
    public var brewSearchError: String? = nil
    public var systemUpdates: [SystemUpdate] = []
    public var scanningSystemUpdates = false
    public var systemUpdatesError: String? = nil
    public var crashReports: [CrashReportEntry] = []
    public var activeDownloadTask: URLSessionDownloadTask? = nil
    private var needsFollowUpRefresh = false
    public var onChange: (() -> Void)? = nil
    public var onStatusUpdate: ((String, AppStatus) -> Void)? = nil

    public init() {
        self.config = AppConfig.load(from: paths.configFile)
        if let data = try? Data(contentsOf: paths.catalogCacheFile),
           let cached = try? CatalogLoader.parse(data) {
            self.catalog = cached
        } else {
            self.catalog = CatalogLoader.bundledCatalog()
        }
        rebuildInitialItems()
        self.crashReports = CrashReporter.scanAllReports()
    }

    public func refreshCrashReports() {
        crashReports = CrashReporter.scanAllReports()
        onChange?()
    }

    public func deleteCrashReport(_ entry: CrashReportEntry) {
        CrashReporter.deleteReport(entry)
        refreshCrashReports()
    }

    public func copyCrashReport(_ entry: CrashReportEntry) {
        NSPasteboard.general.clearContents()
        NSPasteboard.general.setString(entry.fullMarkdown, forType: .string)
        pushLog("Copied crash report for \(entry.appName) to clipboard.")
    }

    public func reportCrashOnGitHub(_ entry: CrashReportEntry) {
        if let url = CrashReporter.githubIssueURL(for: entry) {
            NSWorkspace.shared.open(url)
            pushLog("Opened GitHub crash report for \(entry.appName).")
        }
    }

    private func rebuildInitialItems() {
        let customIds = Set(config.customApps.map { $0.id.lowercased() })
        let merged = CatalogLoader.merge(base: catalog.apps, custom: config.customApps)
        self.items = merged.map { app in
            AppItem(id: app.id, catalog: app, isCustom: customIds.contains(app.id.lowercased()))
        }
    }

    public var updatesCount: Int {
        items.filter { $0.status.hasUpdate }.count
    }

    public func pushLog(_ line: String) {
        DispatchQueue.main.async {
            self.logs.append(line)
            if self.logs.count > 400 {
                self.logs.removeFirst(self.logs.count - 400)
            }
            self.onChange?()
        }
    }

    public func startRefresh(force: Bool) {
        guard !isRefreshing else {
            needsFollowUpRefresh = true
            return
        }
        isRefreshing = true
        needsFollowUpRefresh = false
        bannerMessage = nil
        onChange?()

        let catalogURLStr = config.catalogURL
        let baseCatalog = catalog
        let customApps = config.customApps
        let paths = self.paths

        DispatchQueue.global(qos: .userInitiated).async {
            var activeCatalog = baseCatalog
            var banner: String? = nil

            // 1. Fetch remote catalog.json from primary URL (VPS), falling back to GitHub if unreachable.
            if let url = URL(string: catalogURLStr), (url.scheme == "http" || url.scheme == "https") {
                var loadedFromPrimary = false
                do {
                    let (data, status) = try Self.httpGetSync(url: url, accept: "application/json")
                    if (200...299).contains(status) {
                        let parsed = try CatalogLoader.parse(data)
                        activeCatalog = parsed
                        try? FileManager.default.createDirectory(at: paths.catalogCacheFile.deletingLastPathComponent(), withIntermediateDirectories: true)
                        try? data.write(to: paths.catalogCacheFile, options: .atomic)
                        loadedFromPrimary = true
                    }
                } catch {}
                if !loadedFromPrimary,
                   catalogURLStr != fallbackGitHubCatalogURLString,
                   let fbURL = URL(string: fallbackGitHubCatalogURLString) {
                    if let (data, status) = try? Self.httpGetSync(url: fbURL, accept: "application/json"),
                       (200...299).contains(status),
                       let parsed = try? CatalogLoader.parse(data) {
                        activeCatalog = parsed
                        try? data.write(to: paths.catalogCacheFile, options: .atomic)
                        banner = "VPS catalog unavailable — using GitHub fallback."
                    } else {
                        banner = "Offline/cached catalog."
                    }
                }
            }

            // 2. Detect Homebrew, MacPorts (Intel Mac alternative), and Cargo.
            let brew = Homebrew.findBrewExecutable()
            let port = MacPorts.findPortExecutable()
            let cargo = CargoPackages.findCargoExecutable()
            var brewFormulae: [String: String] = [:]
            var brewCasks: [String: String] = [:]
            var outdatedFormulae: [String: String] = [:]
            var outdatedCasks: [String: String] = [:]
            var installedPorts: [String: String] = [:]
            var outdatedPorts: [String: String] = [:]
            var installedCrates: [String: String] = [:]

            if let brew = brew {
                if let (_, out) = try? Self.runCaptured(brew, args: ["list", "--versions"]) {
                    brewFormulae = Homebrew.parseListVersions(out, isCask: false)
                }
                if let (_, out) = try? Self.runCaptured(brew, args: ["list", "--cask", "--versions"]) {
                    brewCasks = Homebrew.parseListVersions(out, isCask: true)
                }
                if let (_, out) = try? Self.runCaptured(brew, args: ["outdated", "--json=v2"]),
                   let data = out.data(using: .utf8) {
                    let parsed = Homebrew.parseOutdatedJSON(data)
                    outdatedFormulae = parsed.formulae
                    outdatedCasks = parsed.casks
                }
            }
            if let port = port {
                if let (_, out) = try? Self.runCaptured(port, args: ["installed"]) {
                    installedPorts = MacPorts.parseInstalledOutput(out)
                }
                if let (_, out) = try? Self.runCaptured(port, args: ["outdated"]) {
                    outdatedPorts = MacPorts.parseOutdatedOutput(out)
                }
            }
            if let cargo = cargo {
                if let (_, out) = try? Self.runCaptured(cargo, args: ["install", "--list"]) {
                    installedCrates = CargoPackages.parseInstalledList(out)
                }
            }

            // 3. Merge catalog + custom apps and check installed/update status.
            let customIds = Set(customApps.map { $0.id.lowercased() })
            let merged = CatalogLoader.merge(base: activeCatalog.apps, custom: customApps)
            var releaseCache = ReleaseCache.load(from: paths.releaseCacheFile)
            let now = Date().timeIntervalSince1970
            var cacheDirty = false
            var refreshedItems: [AppItem] = []

            for app in merged {
                var item = AppItem(id: app.id, catalog: app, isCustom: customIds.contains(app.id.lowercased()))
                switch app.source {
                case .githubRelease(let gh):
                    let bundle = AppDetector.findBundle(for: app)
                    item.installedBundle = bundle

                    let cacheKey = "\(gh.owner)/\(gh.repo)".lowercased()
                    var release: ReleaseInfo? = force ? nil : releaseCache.freshRelease(for: cacheKey, now: now)
                    if release == nil, let apiURL = GitHubReleases.releasesListURL(owner: gh.owner, repo: gh.repo) {
                        if let (data, status) = try? Self.httpGetSync(url: apiURL, accept: "application/vnd.github+json"),
                           (200...299).contains(status),
                           let parsed = try? GitHubReleases.parseReleasesJSON(data, source: gh) {
                            release = parsed
                            releaseCache.set(parsed, for: cacheKey, now: now)
                            cacheDirty = true
                        } else if let stale = releaseCache.entries[cacheKey]?.release {
                            release = stale
                        }
                    }
                    item.latestRelease = release

                    if let b = bundle {
                        let installedVer = b.shortVersion ?? ""
                        if let rel = release, !installedVer.isEmpty, SemVer.isNewer(current: installedVer, remoteTag: rel.tagName) {
                            item.status = .updateAvailable(
                                installed: SemVer.displayTag(installedVer),
                                available: SemVer.displayTag(rel.tagName)
                            )
                        } else if installedVer.isEmpty {
                            item.status = .installed(version: nil, unknownVersion: true)
                        } else {
                            item.status = .installed(version: SemVer.displayTag(installedVer), unknownVersion: false)
                        }
                    } else if let cliName = gh.macosCliName, let cliInfo = Self.probeCliBinary(named: cliName) {
                        if let rel = release, let localVer = cliInfo.version, SemVer.isNewer(current: localVer, remoteTag: rel.tagName) {
                            item.status = .updateAvailable(
                                installed: SemVer.displayTag(localVer),
                                available: SemVer.displayTag(rel.tagName)
                            )
                        } else {
                            item.status = .installed(version: cliInfo.version.map(SemVer.displayTag), unknownVersion: cliInfo.version == nil)
                        }
                    } else {
                        item.status = .notInstalled
                    }

                case .homebrew, .winget:
                    item.installedBundle = AppDetector.findBundle(for: app)
                    guard let brewInfo = app.brewIdentifier else {
                        item.status = .notInstalled
                        break
                    }
                    let key = brewInfo.name.lowercased()
                    let installedVer = brewInfo.isCask ? brewCasks[key] : brewFormulae[key]
                    let outdatedVer = brewInfo.isCask ? outdatedCasks[key] : outdatedFormulae[key]
                    if let cur = installedVer {
                        if let avail = outdatedVer {
                            item.status = .updateAvailable(installed: cur, available: avail)
                        } else {
                            item.status = .installed(version: cur, unknownVersion: false)
                        }
                    } else if let b = item.installedBundle {
                        if let direct = app.directMacDownload,
                           let remoteVer = direct.version,
                           let localVer = b.shortVersion,
                           SemVer.isNewer(current: localVer, remoteTag: remoteVer) {
                            item.status = .updateAvailable(installed: localVer, available: remoteVer)
                        } else {
                            item.status = .installed(version: b.shortVersion, unknownVersion: b.shortVersion == nil)
                        }
                    } else if let portName = MacPorts.mappedPortName(for: app.id, formula: brewInfo.isCask ? nil : brewInfo.name),
                              let cur = installedPorts[portName] {
                        if let avail = outdatedPorts[portName] {
                            item.status = .updateAvailable(installed: cur, available: avail)
                        } else {
                            item.status = .installed(version: cur, unknownVersion: false)
                        }
                    } else if let crate = CargoPackages.mappedCrateName(for: app.id, formula: brewInfo.isCask ? nil : brewInfo.name),
                              let cur = installedCrates[crate] {
                        item.status = .installed(version: cur, unknownVersion: false)
                    } else if app.id == "git", let gitVer = Self.probeSystemGitVersion() {
                        item.status = .installed(version: gitVer, unknownVersion: false)
                    } else if brew == nil
                        && (port == nil || MacPorts.mappedPortName(for: app.id, formula: brewInfo.isCask ? nil : brewInfo.name) == nil)
                        && (cargo == nil || CargoPackages.mappedCrateName(for: app.id, formula: brewInfo.isCask ? nil : brewInfo.name) == nil)
                        && app.directMacDownload == nil
                        && app.id != "git" {
                        item.status = .unknown
                    } else {
                        item.status = .notInstalled
                    }
                }
                refreshedItems.append(item)
            }

            if cacheDirty {
                try? releaseCache.save(to: paths.releaseCacheFile)
            }

            // 4. Cache catalog icon PNGs locally for uninstalled apps & remote icons.
            try? FileManager.default.createDirectory(at: paths.iconsDir, withIntermediateDirectories: true)
            for item in refreshedItems {
                if let urlStr = item.catalog.iconURL, urlStr.hasPrefix("https://"), let iconURL = URL(string: urlStr) {
                    let dest = paths.iconsDir.appendingPathComponent("\(item.id).png")
                    if !FileManager.default.fileExists(atPath: dest.path) {
                        if let (data, status) = try? Self.httpGetSync(url: iconURL, accept: "image/png"),
                           (200...299).contains(status), !data.isEmpty {
                            try? data.write(to: dest, options: .atomic)
                        }
                    }
                }
            }

            DispatchQueue.main.async {
                let busyStates = Dictionary(uniqueKeysWithValues: self.items.compactMap { it -> (String, AppStatus)? in
                    (it.status.isBusy && self.queue.contains(it.id)) ? (it.id, it.status) : nil
                })
                for idx in refreshedItems.indices {
                    if let st = busyStates[refreshedItems[idx].id] {
                        refreshedItems[idx].status = st
                    }
                }
                self.catalog = activeCatalog
                self.brewPath = brew
                self.portPath = port
                self.cargoPath = cargo
                self.items = refreshedItems
                self.crashReports = CrashReporter.scanAllReports()
                self.isRefreshing = false
                if brew == nil && banner == nil {
                    var active: [String] = ["Direct HTTPS (.dmg/.zip/.pkg)"]
                    if port != nil { active.append("MacPorts") }
                    if cargo != nil { active.append("Cargo") }
                    banner = "No Homebrew — using \(active.joined(separator: " + "))\(port == nil ? " (install MacPorts for extra Intel Mac CLI tools)" : "")."
                }
                self.bannerMessage = banner
                self.onChange?()
                if self.needsFollowUpRefresh {
                    self.needsFollowUpRefresh = false
                    self.startRefresh(force: false)
                }
            }
        }
    }

    public func scanSystemUpdates() {
        guard !scanningSystemUpdates else { return }
        scanningSystemUpdates = true
        systemUpdatesError = nil
        onChange?()
        DispatchQueue.global(qos: .userInitiated).async {
            do {
                let (_, out) = try Self.runCaptured("/usr/sbin/softwareupdate", args: ["--list"])
                let parsed = SystemUpdates.parseListOutput(out)
                DispatchQueue.main.async {
                    self.systemUpdates = parsed
                    self.scanningSystemUpdates = false
                    self.onChange?()
                }
            } catch {
                DispatchQueue.main.async {
                    self.systemUpdatesError = error.localizedDescription
                    self.scanningSystemUpdates = false
                    self.onChange?()
                }
            }
        }
    }

    public func openSystemSoftwareUpdate() {
        if let url = URL(string: "x-apple.systempreferences:com.apple.Software-Update-Settings.extension") {
            NSWorkspace.shared.open(url)
        }
    }

    public func searchHomebrew(query: String) {
        let q = query.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !q.isEmpty else {
            brewSearchResults = []
            brewSearchError = nil
            onChange?()
            return
        }
        if let brew = brewPath ?? Homebrew.findBrewExecutable() {
            brewSearching = true
            brewSearchError = nil
            onChange?()
            DispatchQueue.global(qos: .userInitiated).async {
                do {
                    let (_, out) = try Self.runCaptured(brew, args: ["search", q])
                    let results = Homebrew.parseSearchOutput(out)
                    DispatchQueue.main.async {
                        self.brewSearching = false
                        self.brewSearchResults = results
                        self.onChange?()
                    }
                } catch {
                    DispatchQueue.main.async {
                        self.brewSearching = false
                        self.brewSearchError = error.localizedDescription
                        self.brewSearchResults = []
                        self.onChange?()
                    }
                }
            }
            return
        }

        if let port = portPath ?? MacPorts.findPortExecutable() {
            brewSearching = true
            brewSearchError = nil
            onChange?()
            DispatchQueue.global(qos: .userInitiated).async {
                do {
                    let (_, out) = try Self.runCaptured(port, args: ["search", "--line", "--name", q])
                    let results = MacPorts.parseSearchOutput(out)
                    DispatchQueue.main.async {
                        self.brewSearching = false
                        self.brewSearchResults = results
                        self.onChange?()
                    }
                } catch {
                    DispatchQueue.main.async {
                        self.brewSearching = false
                        self.brewSearchError = error.localizedDescription
                        self.brewSearchResults = []
                        self.onChange?()
                    }
                }
            }
            return
        }

        if cargoPath != nil || CargoPackages.findCargoExecutable() != nil,
           let encoded = q.addingPercentEncoding(withAllowedCharacters: .urlQueryAllowed),
           let url = URL(string: "https://crates.io/api/v1/crates?q=\(encoded)&per_page=25") {
            brewSearching = true
            brewSearchError = nil
            onChange?()
            DispatchQueue.global(qos: .userInitiated).async {
                do {
                    let (data, status) = try Self.httpGetSync(url: url, accept: "application/json")
                    guard (200...299).contains(status) else {
                        throw NSError(domain: "MacAppManager", code: status, userInfo: [NSLocalizedDescriptionKey: "crates.io returned HTTP \(status)"])
                    }
                    let results = CargoPackages.parseCratesSearchJSON(data)
                    DispatchQueue.main.async {
                        self.brewSearching = false
                        self.brewSearchResults = results
                        self.onChange?()
                    }
                } catch {
                    DispatchQueue.main.async {
                        self.brewSearching = false
                        self.brewSearchError = error.localizedDescription
                        self.brewSearchResults = []
                        self.onChange?()
                    }
                }
            }
            return
        }

        brewSearchError = "No CLI package manager found. Install MacPorts (macports.org) or Cargo (rustup.rs) to search packages without Homebrew."
        brewSearchResults = []
        onChange?()
    }

    public func enqueue(appId: String, kind: JobKind, fromBatch: Bool) {
        guard let idx = items.firstIndex(where: { $0.id == appId }) else { return }
        let app = items[idx].catalog
        let job = QueuedJob(
            appId: app.id,
            appName: app.macDisplayName,
            kind: kind,
            fromBatch: fromBatch,
            isSelfUpdate: app.id.caseInsensitiveCompare("rust-app-manager") == .orderedSame && kind == .update
        )
        if queue.enqueue(job) {
            items[idx].status = .queued(kind)
            pumpQueue()
            onChange?()
        }
    }

    public func updateAll() {
        let ids = items.filter { $0.status.hasUpdate }.map(\.id)
        for id in ids {
            enqueue(appId: id, kind: .update, fromBatch: true)
        }
    }

    public func cancelPending() {
        activeDownloadTask?.cancel()
        activeDownloadTask = nil
        let removed = queue.cancelPending()
        for r in removed {
            if let idx = items.firstIndex(where: { $0.id == r.appId }) {
                items[idx].status = .unknown
            }
        }
        pushLog("[cancel] Cancelled pending job(s).")
        onChange?()
    }

    public func openApp(_ item: AppItem) {
        if let bundle = item.installedBundle {
            NSWorkspace.shared.openApplication(at: bundle.url, configuration: .init(), completionHandler: nil)
        }
    }

    public func revealInFinder(_ item: AppItem) {
        if let bundle = item.installedBundle {
            NSWorkspace.shared.activateFileViewerSelecting([bundle.url])
        }
    }

    public func addCustomGitHub(repoSpec: String) -> Bool {
        guard let parsed = CatalogLoader.parseRepoSpec(repoSpec) else { return false }
        let app = CatalogApp.fromUserGitHub(owner: parsed.owner, repo: parsed.repo)
        config.customApps.append(app)
        try? config.save(to: paths.configFile)
        startRefresh(force: true)
        return true
    }

    public func addAndInstallBrew(_ pkg: BrewPackage) {
        let app = CatalogApp.fromHomebrew(packageName: pkg.name, displayName: pkg.name, isCask: pkg.isCask)
        if !items.contains(where: { $0.id == app.id }) {
            config.customApps.append(app)
            try? config.save(to: paths.configFile)
            items.append(AppItem(id: app.id, catalog: app, isCustom: true))
        }
        enqueue(appId: app.id, kind: .install, fromBatch: false)
    }

    public func removeCustom(appId: String) {
        config.customApps.removeAll { $0.id.caseInsensitiveCompare(appId) == .orderedSame }
        items.removeAll { $0.id == appId }
        try? config.save(to: paths.configFile)
        onChange?()
    }

    public func setCatalogURL(_ url: String) {
        config.catalogURL = url
        try? config.save(to: paths.configFile)
        startRefresh(force: true)
    }

    private func pumpQueue() {
        guard queue.active == nil else { return }
        if queue.shouldPauseSelfUpdate {
            bannerMessage = "Self-update paused because an earlier update failed. Review the log first."
            onChange?()
            return
        }
        guard let job = queue.popNext() else {
            if !queue.skippedRunning.isEmpty {
                let skipped = queue.skippedRunning.joined(separator: ", ")
                bannerMessage = "Skipped running app(s): \(skipped). Quit them and update again."
            }
            queue.resetBatchStatsIfIdle()
            onChange?()
            return
        }
        guard let item = items.first(where: { $0.id == job.appId }) else {
            queue.finishActive(failed: true)
            pumpQueue()
            return
        }
        updateStatus(job.appId, .running(job.kind, label: "Starting...", progress: nil))
        DispatchQueue.global(qos: .userInitiated).async {
            let outcome = self.executeJob(job, item: item)
            DispatchQueue.main.async {
                let failed: Bool
                switch outcome {
                case .success:
                    failed = false
                    self.pushLog("[done] \(job.appName) finished.")
                    self.updateStatus(job.appId, .unknown)
                case .skippedRunning(let name):
                    failed = false
                    self.updateStatus(job.appId, .unknown)
                    if job.fromBatch {
                        self.queue.skippedRunning.append(name)
                    } else {
                        let alert = NSAlert()
                        alert.messageText = "Quit \(name) to Update"
                        alert.informativeText = "\(name) is currently running and does not support automatic restart updates. Please quit it and click Update again."
                        alert.alertStyle = .warning
                        alert.runModal()
                    }
                case .failed(let msg):
                    failed = true
                    self.pushLog("[error] \(job.appName): \(msg)")
                    self.updateStatus(job.appId, .failed(msg))
                case .selfUpdateLaunched:
                    NSApp.terminate(nil)
                    return
                }
                self.queue.finishActive(failed: failed)
                self.pumpQueue()
                if self.queue.isIdle {
                    self.startRefresh(force: false)
                }
                self.onChange?()
            }
        }
    }

    private enum JobOutcome {
        case success
        case skippedRunning(String)
        case failed(String)
        case selfUpdateLaunched
    }

    private func updateStatus(_ appId: String, _ status: AppStatus) {
        DispatchQueue.main.async {
            guard let idx = self.items.firstIndex(where: { $0.id == appId }) else { return }
            let previous = self.items[idx].status
            guard previous != status else { return }
            self.items[idx].status = status
            // Fast path: if only a running progress label changed, update just that card without rebuilding all 29 cards.
            if case .running = previous, case .running = status, let handler = self.onStatusUpdate {
                handler(appId, status)
            } else {
                self.onChange?()
            }
        }
    }

    private func executeJob(_ job: QueuedJob, item: AppItem) -> JobOutcome {
        pushLog("=== \(job.kind.gerund) \(job.appName) ===")
        switch item.catalog.source {
        case .githubRelease(let gh):
            if job.kind == .update && !job.isSelfUpdate && !gh.macosSupportsWaitPid,
               let bundleId = gh.macosBundleId,
               !NSRunningApplication.runningApplications(withBundleIdentifier: bundleId).isEmpty {
                return .skippedRunning(job.appName)
            }

            if job.kind == .uninstall {
                if let cliName = gh.macosCliName, let cli = Self.probeCliBinary(named: cliName) {
                    do {
                        try FileManager.default.removeItem(atPath: cli.path)
                        pushLog("Removed CLI binary \(cli.path)")
                        return .success
                    } catch {
                        return .failed(error.localizedDescription)
                    }
                }
                if let bundle = item.installedBundle {
                    do {
                        try FileManager.default.trashItem(at: bundle.url, resultingItemURL: nil)
                        pushLog("Moved \(bundle.url.path) to Trash.")
                        return .success
                    } catch {
                        return .failed(error.localizedDescription)
                    }
                }
                return .failed("App bundle not found.")
            }

            guard let release = item.latestRelease,
                  let dlStr = release.downloadURL,
                  let dlURL = URL(string: dlStr) else {
                return .failed("No macOS installer asset found in latest GitHub release.")
            }
            let assetName = release.assetName ?? "setup"
            let localFileName = assetName.lowercased().hasPrefix(item.id.lowercased())
                ? assetName
                : "\(item.id)-\(assetName)"
            let dest = paths.downloadDir.appendingPathComponent(localFileName)
            try? FileManager.default.createDirectory(at: paths.downloadDir, withIntermediateDirectories: true)

            pushLog("Downloading \(dlStr)")
            updateStatus(job.appId, .running(job.kind, label: "Downloading...", progress: nil))
            do {
                let data = try Self.downloadFileSync(url: dlURL) { done, total in
                    let frac = total > 0 ? Double(done) / Double(total) : nil
                    let mb = Double(done) / 1_048_576.0
                    let label = total > 0
                        ? String(format: "Downloading %.1f / %.1f MB", mb, Double(total) / 1_048_576.0)
                        : String(format: "Downloading %.1f MB", mb)
                    self.updateStatus(job.appId, .running(job.kind, label: label, progress: frac))
                }
                try data.write(to: dest, options: .atomic)
            } catch {
                try? FileManager.default.removeItem(at: dest)
                return .failed(error.localizedDescription)
            }

            if let expected = release.sha256 {
                updateStatus(job.appId, .running(job.kind, label: "Verifying checksum...", progress: nil))
                pushLog("Verifying SHA-256 checksum...")
                guard let actual = try? GitHubReleases.sha256File(at: dest),
                      actual.caseInsensitiveCompare(expected) == .orderedSame else {
                    try? FileManager.default.removeItem(at: dest)
                    return .failed("SHA-256 verification failed.")
                }
                pushLog("SHA-256 verified OK.")
            }

            // Handle .tar.gz CLI binaries (e.g. diffmap) into ~/.local/bin/<name>.
            if dest.lastPathComponent.lowercased().hasSuffix(".tar.gz"), let cliName = gh.macosCliName {
                return installCliTarball(tarball: dest, cliName: cliName)
            }

            // Handle .pkg via macOS Installer app or standalone mac-*-setup binary.
            if dest.pathExtension.lowercased() == "pkg" {
                pushLog("Opening macOS Installer for \(dest.lastPathComponent)")
                NSWorkspace.shared.open(dest)
                return .success
            }

            try? FileManager.default.setAttributes([.posixPermissions: 0o755], ofItemAtPath: dest.path)
            if job.isSelfUpdate {
                let proc = Process()
                proc.executableURL = dest
                proc.arguments = ["--install", "--silent", "--launch", "--wait-pid", "\(ProcessInfo.processInfo.processIdentifier)"]
                do {
                    try proc.run()
                    return .selfUpdateLaunched
                } catch {
                    return .failed(error.localizedDescription)
                }
            }

            updateStatus(job.appId, .running(job.kind, label: "Running installer...", progress: nil))
            pushLog("Running \(dest.lastPathComponent) --install --silent")
            do {
                let code = try Self.runStreaming(dest.path, args: ["--install", "--silent"]) { line in
                    self.pushLog(line)
                }
                try? FileManager.default.removeItem(at: dest)
                return code == 0 ? .success : .failed("Installer exited with code \(code).")
            } catch {
                try? FileManager.default.removeItem(at: dest)
                return .failed(error.localizedDescription)
            }

        case .homebrew, .winget:
            // Prefer Homebrew when installed; otherwise fall back seamlessly to direct HTTPS installers (.zip/.dmg/.pkg) or Apple CLT for Git.
            if let brew = brewPath ?? Homebrew.findBrewExecutable(),
               let info = item.catalog.brewIdentifier {
                let args: [String]
                switch job.kind {
                case .install: args = Homebrew.installArgs(name: info.name, isCask: info.isCask)
                case .update: args = Homebrew.upgradeArgs(name: info.name, isCask: info.isCask)
                case .uninstall: args = Homebrew.uninstallArgs(name: info.name, isCask: info.isCask)
                }
                updateStatus(job.appId, .running(job.kind, label: "\(job.kind.gerund) via Homebrew...", progress: nil))
                pushLog("brew \(args.joined(separator: " "))")
                do {
                    let code = try Self.runStreaming(brew, args: args) { line in
                        self.pushLog(line)
                    }
                    return code == 0 ? .success : .failed("brew exited with code \(code) (see log).")
                } catch {
                    return .failed(error.localizedDescription)
                }
            }

            // 2. Fallback: MacPorts (Intel Mac native alternative to Homebrew).
            if let port = portPath ?? MacPorts.findPortExecutable(),
               let info = item.catalog.brewIdentifier,
               let portName = MacPorts.mappedPortName(for: item.id, formula: info.isCask ? nil : info.name) {
                let actionVerb: String
                switch job.kind {
                case .install: actionVerb = "install"
                case .update: actionVerb = "upgrade"
                case .uninstall: actionVerb = "uninstall"
                }
                let args = [actionVerb, portName]
                let cmdLine = MacPorts.shellCommandLine(portPath: port, args: args)
                updateStatus(job.appId, .running(job.kind, label: "\(job.kind.gerund) via MacPorts...", progress: nil))
                pushLog("MacPorts: \(cmdLine)")
                let escaped = cmdLine.replacingOccurrences(of: "\\", with: "\\\\").replacingOccurrences(of: "\"", with: "\\\"")
                let script = "do shell script \"\(escaped)\" with administrator privileges"
                do {
                    let code = try Self.runStreaming("/usr/bin/osascript", args: ["-e", script]) { line in
                        self.pushLog(line)
                    }
                    return code == 0 ? .success : .failed("MacPorts exited with code \(code) (see log).")
                } catch {
                    return .failed(error.localizedDescription)
                }
            }

            // 3. Fallback: Cargo (zero-sudo Rust CLI tool installer).
            if let cargo = cargoPath ?? CargoPackages.findCargoExecutable(),
               let info = item.catalog.brewIdentifier,
               let crate = CargoPackages.mappedCrateName(for: item.id, formula: info.isCask ? nil : info.name) {
                let args = (job.kind == .uninstall)
                    ? CargoPackages.uninstallArgs(crate: crate)
                    : CargoPackages.installArgs(crate: crate)
                updateStatus(job.appId, .running(job.kind, label: "\(job.kind.gerund) via Cargo...", progress: nil))
                pushLog("cargo \(args.joined(separator: " "))")
                do {
                    let code = try Self.runStreaming(cargo, args: args) { line in
                        self.pushLog(line)
                    }
                    return code == 0 ? .success : .failed("cargo exited with code \(code) (see log).")
                } catch {
                    return .failed(error.localizedDescription)
                }
            }

            if job.kind == .uninstall {
                if let bundle = item.installedBundle {
                    do {
                        try FileManager.default.trashItem(at: bundle.url, resultingItemURL: nil)
                        pushLog("Moved \(bundle.url.path) to Trash.")
                        return .success
                    } catch {
                        return .failed(error.localizedDescription)
                    }
                }
                return .failed("App bundle not found to uninstall.")
            }

            if item.id == "git" {
                pushLog("Triggering Apple Command Line Tools installer (xcode-select --install)...")
                let proc = Process()
                proc.executableURL = URL(fileURLWithPath: "/usr/bin/xcode-select")
                proc.arguments = ["--install"]
                try? proc.run()
                return .success
            }

            guard let direct = item.catalog.directMacDownload,
                  let dlURL = URL(string: direct.url),
                  let archiveType = direct.type else {
                return .failed("No compatible package backend (Homebrew, MacPorts, Cargo) or direct macOS download URL configured for this package.")
            }
            return executeDirectMacInstall(job: job, item: item, url: dlURL, archiveType: archiveType)
        }
    }

    private func executeDirectMacInstall(job: QueuedJob, item: AppItem, url: URL, archiveType: DirectArchiveType) -> JobOutcome {
        let fm = FileManager.default
        let workDir = paths.downloadDir.appendingPathComponent("direct-\(item.id)-\(UUID().uuidString)", isDirectory: true)
        try? fm.createDirectory(at: workDir, withIntermediateDirectories: true)
        defer { try? fm.removeItem(at: workDir) }

        let archiveFile = workDir.appendingPathComponent("\(item.id).\(archiveType.rawValue)")
        pushLog("Direct download (\(archiveType.rawValue)): \(url.absoluteString)")
        updateStatus(job.appId, .running(job.kind, label: "Downloading...", progress: nil))
        do {
            let data = try Self.downloadFileSync(url: url) { done, total in
                let frac = total > 0 ? Double(done) / Double(total) : nil
                let mb = Double(done) / 1_048_576.0
                let label = total > 0
                    ? String(format: "Downloading %.1f / %.1f MB", mb, Double(total) / 1_048_576.0)
                    : String(format: "Downloading %.1f MB", mb)
                self.updateStatus(job.appId, .running(job.kind, label: label, progress: frac))
            }
            try data.write(to: archiveFile, options: .atomic)
        } catch {
            return .failed(error.localizedDescription)
        }

        if archiveType == .pkg {
            pushLog("Opening macOS Installer for \(archiveFile.lastPathComponent)")
            NSWorkspace.shared.open(archiveFile)
            return .success
        }

        let targetRoot = FileManager.default.homeDirectoryForCurrentUser.appendingPathComponent("Applications", isDirectory: true)
        try? fm.createDirectory(at: targetRoot, withIntermediateDirectories: true)

        if archiveType == .zip {
            let extractDir = workDir.appendingPathComponent("extract", isDirectory: true)
            try? fm.createDirectory(at: extractDir, withIntermediateDirectories: true)
            updateStatus(job.appId, .running(job.kind, label: "Extracting...", progress: nil))
            pushLog("Extracting archive via ditto...")
            guard (try? Self.runCaptured("/usr/bin/ditto", args: ["-xk", archiveFile.path, extractDir.path]).0) == 0,
                  let appBundle = DirectInstaller.findAppBundle(in: extractDir) else {
                return .failed("Failed to extract .app bundle from ZIP archive.")
            }
            return installExtractedApp(appBundle, targetRoot: targetRoot)
        }

        // .dmg mount -> copy .app -> detach
        updateStatus(job.appId, .running(job.kind, label: "Mounting DMG...", progress: nil))
        pushLog("Mounting DMG via hdiutil...")
        let proc = Process()
        proc.executableURL = URL(fileURLWithPath: "/usr/bin/hdiutil")
        proc.arguments = ["attach", archiveFile.path, "-nobrowse", "-quiet", "-plist"]
        let pipe = Pipe()
        proc.standardOutput = pipe
        do {
            try proc.run()
        } catch {
            return .failed("hdiutil failed: \(error.localizedDescription)")
        }
        let plistData = pipe.fileHandleForReading.readDataToEndOfFile()
        proc.waitUntilExit()
        let mounts = DirectInstaller.parseMountPoints(plistData: plistData)
        guard proc.terminationStatus == 0, let mountPath = mounts.first else {
            return .failed("Failed to mount DMG image.")
        }
        defer {
            let detach = Process()
            detach.executableURL = URL(fileURLWithPath: "/usr/bin/hdiutil")
            detach.arguments = ["detach", mountPath, "-quiet", "-force"]
            try? detach.run()
            detach.waitUntilExit()
        }
        guard let appBundle = DirectInstaller.findAppBundle(in: URL(fileURLWithPath: mountPath, isDirectory: true)) else {
            return .failed("No .app bundle found inside DMG.")
        }
        return installExtractedApp(appBundle, targetRoot: targetRoot)
    }

    private func installExtractedApp(_ sourceApp: URL, targetRoot: URL) -> JobOutcome {
        let fm = FileManager.default
        let dest = targetRoot.appendingPathComponent(sourceApp.lastPathComponent, isDirectory: true)
        if fm.fileExists(atPath: dest.path) {
            try? fm.removeItem(at: dest)
        }
        pushLog("Installing \(sourceApp.lastPathComponent) to \(dest.path)")
        do {
            let (code, out) = try Self.runCaptured("/usr/bin/ditto", args: [sourceApp.path, dest.path])
            if code != 0 {
                return .failed("Failed to copy app bundle: \(out)")
            }
            // Clear quarantine flag on user-requested direct downloads.
            _ = try? Self.runCaptured("/usr/bin/xattr", args: ["-dr", "com.apple.quarantine", dest.path])
            return .success
        } catch {
            return .failed(error.localizedDescription)
        }
    }

    private func installCliTarball(tarball: URL, cliName: String) -> JobOutcome {
        let fm = FileManager.default
        let extractDir = paths.downloadDir.appendingPathComponent("cli-\(cliName)-\(UUID().uuidString)", isDirectory: true)
        let binDir = fm.homeDirectoryForCurrentUser.appendingPathComponent(".local/bin", isDirectory: true)
        try? fm.createDirectory(at: extractDir, withIntermediateDirectories: true)
        try? fm.createDirectory(at: binDir, withIntermediateDirectories: true)
        defer {
            try? fm.removeItem(at: extractDir)
            try? fm.removeItem(at: tarball)
        }
        pushLog("Extracting CLI archive \(tarball.lastPathComponent)...")
        guard (try? Self.runCaptured("/usr/bin/tar", args: ["-xzf", tarball.path, "-C", extractDir.path]).0) == 0 else {
            return .failed("Failed to extract .tar.gz archive.")
        }
        let candidate = extractDir.appendingPathComponent(cliName)
        guard fm.fileExists(atPath: candidate.path) else {
            return .failed("Binary '\(cliName)' not found inside archive.")
        }
        let dest = binDir.appendingPathComponent(cliName)
        try? fm.removeItem(at: dest)
        do {
            try fm.moveItem(at: candidate, to: dest)
            try fm.setAttributes([.posixPermissions: 0o755], ofItemAtPath: dest.path)
            _ = try? Self.runCaptured("/usr/bin/xattr", args: ["-d", "com.apple.quarantine", dest.path])
            pushLog("Installed CLI binary to \(dest.path)")
            return .success
        } catch {
            return .failed(error.localizedDescription)
        }
    }

    private static func probeCliBinary(named name: String) -> (path: String, version: String?)? {
        let home = FileManager.default.homeDirectoryForCurrentUser.path
        let candidates = [
            "\(home)/.local/bin/\(name)",
            "/usr/local/bin/\(name)",
            "/opt/homebrew/bin/\(name)",
        ]
        for path in candidates where FileManager.default.isExecutableFile(atPath: path) {
            let ver = (try? runCaptured(path, args: ["--version"])).flatMap { code, out in
                code == 0 ? SemVer.parse(out).map { "v\($0.major).\($0.minor).\($0.patch)" } : nil
            }
            return (path, ver)
        }
        return nil
    }

    private static func probeSystemGitVersion() -> String? {
        guard FileManager.default.isExecutableFile(atPath: "/usr/bin/git"),
              let (code, out) = try? runCaptured("/usr/bin/git", args: ["--version"]),
              code == 0 else {
            return nil
        }
        return SemVer.parse(out).map { "v\($0.major).\($0.minor).\($0.patch)" }
    }

    // MARK: - Sync Networking & Process Helpers

    private static func httpGetSync(url: URL, accept: String) throws -> (Data, Int) {
        var req = URLRequest(url: url, timeoutInterval: 20)
        req.setValue(accept, forHTTPHeaderField: "Accept")
        req.setValue("mac-app-manager/0.4.2", forHTTPHeaderField: "User-Agent")
        let sem = DispatchSemaphore(value: 0)
        var result: Result<(Data, Int), Error>?
        URLSession.shared.dataTask(with: req) { data, resp, err in
            if let err = err {
                result = .failure(err)
            } else {
                let code = (resp as? HTTPURLResponse)?.statusCode ?? 0
                result = .success((data ?? Data(), code))
            }
            sem.signal()
        }.resume()
        sem.wait()
        return try result!.get()
    }

    private static func downloadFileSync(url: URL, onProgress: @escaping (Int64, Int64) -> Void) throws -> Data {
        var req = URLRequest(url: url, timeoutInterval: 120)
        req.setValue("application/octet-stream", forHTTPHeaderField: "Accept")
        req.setValue("mac-app-manager/0.4.2", forHTTPHeaderField: "User-Agent")
        let sem = DispatchSemaphore(value: 0)
        var result: Result<Data, Error>?
        let delegate = DownloadDelegate(onProgress: onProgress) { res in
            result = res
            sem.signal()
        }
        let session = URLSession(configuration: .ephemeral, delegate: delegate, delegateQueue: nil)
        session.dataTask(with: req).resume()
        sem.wait()
        session.finishTasksAndInvalidate()
        return try result!.get()
    }

    private static func runCaptured(_ executable: String, args: [String]) throws -> (Int32, String) {
        let proc = Process()
        proc.executableURL = URL(fileURLWithPath: executable)
        proc.arguments = args
        let pipe = Pipe()
        proc.standardOutput = pipe
        proc.standardError = pipe
        try proc.run()
        let data = pipe.fileHandleForReading.readDataToEndOfFile()
        proc.waitUntilExit()
        return (proc.terminationStatus, String(decoding: data, as: UTF8.self))
    }

    private static func runStreaming(_ executable: String, args: [String], onLine: @escaping (String) -> Void) throws -> Int32 {
        let proc = Process()
        proc.executableURL = URL(fileURLWithPath: executable)
        proc.arguments = args
        let pipe = Pipe()
        proc.standardOutput = pipe
        proc.standardError = pipe
        let handle = pipe.fileHandleForReading
        var buffer = Data()
        handle.readabilityHandler = { h in
            let chunk = h.availableData
            guard !chunk.isEmpty else { return }
            buffer.append(chunk)
            while let nl = buffer.firstIndex(of: 0x0A) {
                let lineData = buffer[..<nl]
                buffer.removeSubrange(...nl)
                let line = String(decoding: lineData, as: UTF8.self).trimmingCharacters(in: .whitespacesAndNewlines)
                if !line.isEmpty { onLine(line) }
            }
        }
        try proc.run()
        proc.waitUntilExit()
        handle.readabilityHandler = nil
        if !buffer.isEmpty {
            let line = String(decoding: buffer, as: UTF8.self).trimmingCharacters(in: .whitespacesAndNewlines)
            if !line.isEmpty { onLine(line) }
        }
        return proc.terminationStatus
    }
}

private final class DownloadDelegate: NSObject, URLSessionDataDelegate {
    private var data = Data()
    private var expectedLength: Int64 = 0
    private var lastProgressEmit: CFAbsoluteTime = 0
    private var completed = false
    private let onProgress: (Int64, Int64) -> Void
    private let completion: (Result<Data, Error>) -> Void

    init(onProgress: @escaping (Int64, Int64) -> Void, completion: @escaping (Result<Data, Error>) -> Void) {
        self.onProgress = onProgress
        self.completion = completion
    }

    private func finish(_ result: Result<Data, Error>) {
        guard !completed else { return }
        completed = true
        completion(result)
    }

    func urlSession(_ session: URLSession, dataTask: URLSessionDataTask, didReceive response: URLResponse, completionHandler: @escaping (URLSession.ResponseDisposition) -> Void) {
        if let http = response as? HTTPURLResponse, !(200...299).contains(http.statusCode) {
            finish(.failure(NSError(domain: "MacAppManager", code: http.statusCode, userInfo: [NSLocalizedDescriptionKey: "HTTP \(http.statusCode)"])))
            completionHandler(.cancel)
            return
        }
        expectedLength = max(0, response.expectedContentLength)
        completionHandler(.allow)
    }

    func urlSession(_ session: URLSession, dataTask: URLSessionDataTask, didReceive chunk: Data) {
        data.append(chunk)
        let now = CFAbsoluteTimeGetCurrent()
        let count = Int64(data.count)
        let isDone = expectedLength > 0 && count >= expectedLength
        if isDone || (now - lastProgressEmit) >= 0.15 {
            lastProgressEmit = now
            onProgress(count, expectedLength)
        }
    }

    func urlSession(_ session: URLSession, task: URLSessionTask, didCompleteWithError error: Error?) {
        if let error = error {
            finish(.failure(error))
        } else {
            finish(.success(data))
        }
    }
}
