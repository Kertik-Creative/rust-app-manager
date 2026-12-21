import Foundation

/// Alternative package managers for macOS (especially Intel Macs without Homebrew support):
/// - **MacPorts** (`/opt/local/bin/port`): full x86_64/arm64 native macOS package manager.
/// - **Cargo** (`~/.cargo/bin/cargo`): zero-sudo Rust CLI tool manager via crates.io.
public enum MacPorts {
    public static func findPortExecutable() -> String? {
        let candidates = ["/opt/local/bin/port", "/usr/local/bin/port"]
        for path in candidates where FileManager.default.isExecutableFile(atPath: path) {
            return path
        }
        return nil
    }

    public static func mappedPortName(for catalogId: String, formula: String?) -> String? {
        switch catalogId.lowercased() {
        case "ripgrep": return "ripgrep"
        case "jq": return "jq"
        case "fd": return "fd"
        case "fzf": return "fzf"
        case "git": return "git"
        case "neovim": return "neovim"
        case "python": return "python312"
        case "nodejs": return "nodejs22"
        case "7zip": return "7zip"
        case "p7zip": return "p7zip"
        default:
            if let f = formula?.trimmingCharacters(in: .whitespaces), !f.isEmpty {
                return f.lowercased()
            }
            return nil
        }
    }

    /// Parses `port installed` output lines such as:
    /// `  ripgrep @14.1.1_0 (active)`
    public static func parseInstalledOutput(_ output: String) -> [String: String] {
        var map: [String: String] = [:]
        for raw in output.split(whereSeparator: \.isNewline) {
            let line = raw.trimmingCharacters(in: .whitespaces)
            if line.isEmpty || line.hasPrefix("The following ports") || line.hasPrefix("None") {
                continue
            }
            let parts = line.split(whereSeparator: \.isWhitespace).map(String.init)
            guard parts.count >= 2, parts[1].hasPrefix("@") else { continue }
            let name = parts[0].lowercased()
            let ver = String(parts[1].dropFirst()).split(separator: "_").first.map(String.init) ?? ""
            if !ver.isEmpty {
                // Prefer active version if multiple versions exist
                if line.contains("(active)") || map[name] == nil {
                    map[name] = ver
                }
            }
        }
        return map
    }

    /// Parses `port outdated` output lines such as:
    /// `ripgrep                        14.1.0_0 < 14.1.1_0`
    public static func parseOutdatedOutput(_ output: String) -> [String: String] {
        var map: [String: String] = [:]
        for raw in output.split(whereSeparator: \.isNewline) {
            let line = raw.trimmingCharacters(in: .whitespaces)
            if line.isEmpty || line.hasPrefix("The following") || line.hasPrefix("No installed") {
                continue
            }
            let parts = line.split(whereSeparator: \.isWhitespace).map(String.init)
            if let ltIdx = parts.firstIndex(of: "<"), parts.count > ltIdx + 1, !parts.isEmpty {
                let name = parts[0].lowercased()
                let avail = parts[ltIdx + 1].split(separator: "_").first.map(String.init) ?? parts[ltIdx + 1]
                map[name] = avail
            }
        }
        return map
    }

    /// Parses `port search --line --name <query>` (tab-separated: name, version, category, description).
    public static func parseSearchOutput(_ output: String) -> [BrewPackage] {
        var results: [BrewPackage] = []
        for raw in output.split(whereSeparator: \.isNewline) {
            let line = raw.trimmingCharacters(in: .whitespaces)
            if line.isEmpty || line.hasPrefix("No match") { continue }
            let cols = line.split(separator: "\t").map(String.init)
            if cols.count >= 2 {
                let name = cols[0].trimmingCharacters(in: .whitespaces)
                let ver = cols[1].trimmingCharacters(in: .whitespaces)
                if !name.isEmpty {
                    results.append(BrewPackage(name: name, version: ver, isCask: false))
                }
            }
        }
        return Array(results.prefix(40))
    }

    public static func shellCommandLine(portPath: String, args: [String]) -> String {
        func quote(_ s: String) -> String {
            "'" + s.replacingOccurrences(of: "'", with: "'\\''") + "'"
        }
        return ([quote(portPath)] + args.map(quote)).joined(separator: " ")
    }
}

public enum CargoPackages {
    public static func findCargoExecutable() -> String? {
        let home = FileManager.default.homeDirectoryForCurrentUser.path
        let candidates = [
            "\(home)/.cargo/bin/cargo",
            "/usr/local/bin/cargo",
            "/opt/homebrew/bin/cargo",
        ]
        for path in candidates where FileManager.default.isExecutableFile(atPath: path) {
            return path
        }
        return nil
    }

    public static func mappedCrateName(for catalogId: String, formula: String?) -> String? {
        switch catalogId.lowercased() {
        case "ripgrep": return "ripgrep"
        case "fd": return "fd-find"
        default:
            _ = formula
            return nil
        }
    }

    /// Parses `cargo install --list` headers such as:
    /// `ripgrep v14.1.1:`
    public static func parseInstalledList(_ output: String) -> [String: String] {
        var map: [String: String] = [:]
        for raw in output.split(whereSeparator: \.isNewline) {
            if raw.first?.isWhitespace == true { continue }
            let line = raw.trimmingCharacters(in: .whitespaces)
            guard line.hasSuffix(":") else { continue }
            let parts = line.dropLast().split(whereSeparator: \.isWhitespace).map(String.init)
            guard parts.count >= 2 else { continue }
            let crate = parts[0].lowercased()
            let ver = parts[1].hasPrefix("v") ? String(parts[1].dropFirst()) : parts[1]
            map[crate] = ver
        }
        return map
    }

    public static func parseCratesSearchJSON(_ data: Data) -> [BrewPackage] {
        struct Root: Decodable {
            struct Crate: Decodable {
                let name: String
                let maxVersion: String?
                let maxStableVersion: String?
                enum CodingKeys: String, CodingKey {
                    case name
                    case maxVersion = "max_version"
                    case maxStableVersion = "max_stable_version"
                }
            }
            let crates: [Crate]?
        }
        guard let root = try? JSONDecoder().decode(Root.self, from: data) else {
            return []
        }
        return (root.crates ?? []).prefix(25).map { c in
            BrewPackage(
                name: c.name,
                version: c.maxStableVersion ?? c.maxVersion ?? "",
                isCask: false
            )
        }
    }

    public static func installArgs(crate: String) -> [String] {
        ["install", "--locked", crate]
    }

    public static func uninstallArgs(crate: String) -> [String] {
        ["uninstall", crate]
    }
}
