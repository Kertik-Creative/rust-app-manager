import Foundation

public struct InstalledBundle: Equatable, Sendable {
    public let url: URL
    public let bundleIdentifier: String?
    public let shortVersion: String?
}

public enum AppDetector {
    public static func applicationSearchRoots() -> [URL] {
        let home = FileManager.default.homeDirectoryForCurrentUser
        return [
            home.appendingPathComponent("Applications", isDirectory: true),
            URL(fileURLWithPath: "/Applications", isDirectory: true),
        ]
    }

    public static func findBundle(for app: CatalogApp, roots: [URL] = applicationSearchRoots()) -> InstalledBundle? {
        let targetBundleId: String?
        let targetAppNames: [String]
        switch app.source {
        case .githubRelease(let gh):
            targetBundleId = gh.macosBundleId
            var names: [String] = []
            if let n = gh.macosAppName, !n.isEmpty { names.append(n) }
            names.append("\(app.macDisplayName).app")
            targetAppNames = names
        case .homebrew(let hb):
            targetBundleId = nil
            targetAppNames = hb.macosAppName.map { [$0] } ?? ["\(app.macDisplayName).app"]
        case .winget(let wg):
            targetBundleId = nil
            targetAppNames = wg.macosAppName.map { [$0] } ?? ["\(app.macDisplayName).app"]
        }

        // 1. Direct app bundle path match (fast path).
        for root in roots {
            for appName in targetAppNames {
                let candidate = root.appendingPathComponent(appName, isDirectory: true)
                if FileManager.default.fileExists(atPath: candidate.path) {
                    return readBundleInfo(at: candidate)
                }
            }
        }

        // 2. Fallback bundle identifier scan.
        if let wantedId = targetBundleId, !wantedId.isEmpty {
            let fm = FileManager.default
            for root in roots {
                guard let items = try? fm.contentsOfDirectory(at: root, includingPropertiesForKeys: nil, options: [.skipsHiddenFiles]) else {
                    continue
                }
                for item in items where item.pathExtension.lowercased() == "app" {
                    if let info = readBundleInfo(at: item),
                       info.bundleIdentifier?.caseInsensitiveCompare(wantedId) == .orderedSame {
                        return info
                    }
                }
            }
        }

        return nil
    }

    public static func readBundleInfo(at appURL: URL) -> InstalledBundle? {
        let plistURL = appURL.appendingPathComponent("Contents/Info.plist")
        guard let data = try? Data(contentsOf: plistURL),
              let dict = try? PropertyListSerialization.propertyList(from: data, format: nil) as? [String: Any] else {
            return InstalledBundle(url: appURL, bundleIdentifier: nil, shortVersion: nil)
        }
        let bundleId = dict["CFBundleIdentifier"] as? String
        let shortVer = (dict["CFBundleShortVersionString"] as? String)
            ?? (dict["CFBundleVersion"] as? String)
        return InstalledBundle(url: appURL, bundleIdentifier: bundleId, shortVersion: shortVer)
    }
}
