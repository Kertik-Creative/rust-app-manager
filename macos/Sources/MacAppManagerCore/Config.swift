import Foundation

public let gitHubCacheTTLSeconds: TimeInterval = 15 * 60

public struct AppConfig: Codable, Equatable, Sendable {
    public var catalogURL: String
    public var checkUpdatesOnLaunch: Bool
    public var customApps: [CatalogApp]

    public init(
        catalogURL: String = defaultCatalogURLString,
        checkUpdatesOnLaunch: Bool = true,
        customApps: [CatalogApp] = []
    ) {
        self.catalogURL = catalogURL
        self.checkUpdatesOnLaunch = checkUpdatesOnLaunch
        self.customApps = customApps
    }

    public static func load(from url: URL) -> AppConfig {
        guard let data = try? Data(contentsOf: url),
              let cfg = try? JSONDecoder().decode(AppConfig.self, from: data) else {
            return AppConfig()
        }
        return cfg
    }

    public func save(to url: URL) throws {
        try FileManager.default.createDirectory(
            at: url.deletingLastPathComponent(),
            withIntermediateDirectories: true
        )
        let encoder = JSONEncoder()
        encoder.outputFormatting = [.prettyPrinted, .sortedKeys]
        let data = try encoder.encode(self)
        try data.write(to: url, options: .atomic)
    }
}

public struct ReleaseCache: Codable, Sendable {
    public struct Entry: Codable, Sendable {
        public let fetchedAtUnix: TimeInterval
        public let release: ReleaseInfo
    }

    public var entries: [String: Entry]

    public init(entries: [String: Entry] = [:]) {
        self.entries = entries
    }

    public static func load(from url: URL) -> ReleaseCache {
        guard let data = try? Data(contentsOf: url),
              let cache = try? JSONDecoder().decode(ReleaseCache.self, from: data) else {
            return ReleaseCache()
        }
        return cache
    }

    public func save(to url: URL) throws {
        try FileManager.default.createDirectory(
            at: url.deletingLastPathComponent(),
            withIntermediateDirectories: true
        )
        let data = try JSONEncoder().encode(self)
        try data.write(to: url, options: .atomic)
    }

    public func freshRelease(for key: String, now: TimeInterval, ttl: TimeInterval = gitHubCacheTTLSeconds) -> ReleaseInfo? {
        guard let entry = entries[key], (now - entry.fetchedAtUnix) < ttl else {
            return nil
        }
        return entry.release
    }

    public mutating func set(_ release: ReleaseInfo, for key: String, now: TimeInterval) {
        entries[key] = Entry(fetchedAtUnix: now, release: release)
    }
}

public struct ManagerPaths: Sendable {
    public let dataDir: URL
    public let configFile: URL
    public let catalogCacheFile: URL
    public let releaseCacheFile: URL
    public let iconsDir: URL
    public let downloadDir: URL

    public static func resolve() -> ManagerPaths {
        let appSupport = FileManager.default.urls(for: .applicationSupportDirectory, in: .userDomainMask).first
            ?? URL(fileURLWithPath: NSHomeDirectory()).appendingPathComponent("Library/Application Support", isDirectory: true)
        let dataDir = appSupport.appendingPathComponent("MacAppManager", isDirectory: true)
        let tempDir = FileManager.default.temporaryDirectory
        return ManagerPaths(
            dataDir: dataDir,
            configFile: dataDir.appendingPathComponent("config.json"),
            catalogCacheFile: dataDir.appendingPathComponent("catalog_cache.json"),
            releaseCacheFile: dataDir.appendingPathComponent("release_cache.json"),
            iconsDir: dataDir.appendingPathComponent("icons", isDirectory: true),
            downloadDir: tempDir.appendingPathComponent("mac-app-manager-downloads", isDirectory: true)
        )
    }
}
