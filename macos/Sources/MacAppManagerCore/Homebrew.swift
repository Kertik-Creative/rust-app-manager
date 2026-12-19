import Foundation

public struct BrewPackage: Equatable, Sendable {
    public let name: String
    public let version: String
    public let isCask: Bool
    public let availableVersion: String?

    public init(name: String, version: String, isCask: Bool, availableVersion: String? = nil) {
        self.name = name
        self.version = version
        self.isCask = isCask
        self.availableVersion = availableVersion
    }
}

public enum Homebrew {
    public static func findBrewExecutable() -> String? {
        let candidates = ["/opt/homebrew/bin/brew", "/usr/local/bin/brew"]
        for path in candidates where FileManager.default.isExecutableFile(atPath: path) {
            return path
        }
        return nil
    }

    /// Parses `brew list --versions` (formulae) or `brew list --cask --versions` (casks).
    public static func parseListVersions(_ output: String, isCask: Bool) -> [String: String] {
        var map: [String: String] = [:]
        for line in output.split(whereSeparator: \.isNewline) {
            let parts = line.split(whereSeparator: \.isWhitespace).map(String.init)
            guard parts.count >= 2 else { continue }
            map[parts[0].lowercased()] = parts.last!
        }
        return map
    }

    /// Parses `brew outdated --json=v2` output for both formulae and casks.
    public static func parseOutdatedJSON(_ data: Data) -> (formulae: [String: String], casks: [String: String]) {
        struct OutdatedRoot: Decodable {
            struct Formula: Decodable {
                let name: String
                let currentVersion: String?
                enum CodingKeys: String, CodingKey {
                    case name
                    case currentVersion = "current_version"
                }
            }
            struct Cask: Decodable {
                let name: String
                let currentVersion: String?
                enum CodingKeys: String, CodingKey {
                    case name
                    case currentVersion = "current_version"
                }
            }
            let formulae: [Formula]?
            let casks: [Cask]?
        }

        guard let parsed = try? JSONDecoder().decode(OutdatedRoot.self, from: data) else {
            return ([:], [:])
        }
        var fMap: [String: String] = [:]
        for f in parsed.formulae ?? [] {
            if let v = f.currentVersion, !v.isEmpty {
                fMap[f.name.lowercased()] = v
            }
        }
        var cMap: [String: String] = [:]
        for c in parsed.casks ?? [] {
            if let v = c.currentVersion, !v.isEmpty {
                cMap[c.name.lowercased()] = v
            }
        }
        return (fMap, cMap)
    }

    /// Parses `brew search` output split into formulae and casks sections.
    public static func parseSearchOutput(_ output: String) -> [BrewPackage] {
        var results: [BrewPackage] = []
        var isCask = false
        for raw in output.split(whereSeparator: \.isNewline) {
            let line = raw.trimmingCharacters(in: .whitespaces)
            if line.isEmpty { continue }
            if line.hasPrefix("==> Formulae") {
                isCask = false
                continue
            }
            if line.hasPrefix("==> Casks") {
                isCask = true
                continue
            }
            if line.hasPrefix("==>") || line.hasPrefix("Warning:") || line.hasPrefix("Error:") {
                continue
            }
            for token in line.split(whereSeparator: \.isWhitespace) {
                let name = String(token)
                results.append(BrewPackage(name: name, version: "", isCask: isCask))
            }
        }
        return Array(results.prefix(40))
    }

    public static func installArgs(name: String, isCask: Bool) -> [String] {
        isCask ? ["install", "--cask", name] : ["install", name]
    }

    public static func upgradeArgs(name: String, isCask: Bool) -> [String] {
        isCask ? ["upgrade", "--cask", name] : ["upgrade", name]
    }

    public static func uninstallArgs(name: String, isCask: Bool) -> [String] {
        isCask ? ["uninstall", "--cask", name] : ["uninstall", name]
    }
}
