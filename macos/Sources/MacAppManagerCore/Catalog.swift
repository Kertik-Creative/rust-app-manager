import Foundation

public let defaultCatalogURLString =
    "http://173.212.209.99:8090/catalog.json"
public let fallbackGitHubCatalogURLString =
    "https://raw.githubusercontent.com/Kertik-Creative/rust-app-manager/main/catalog.json"

public struct Catalog: Codable, Equatable, Sendable {
    public let schemaVersion: Int
    public let name: String
    public let apps: [CatalogApp]

    enum CodingKeys: String, CodingKey {
        case schemaVersion = "schema_version"
        case name
        case apps
    }

    public init(schemaVersion: Int = 1, name: String = "", apps: [CatalogApp] = []) {
        self.schemaVersion = schemaVersion
        self.name = name
        self.apps = apps
    }
}

public struct CatalogApp: Codable, Equatable, Sendable, Identifiable {
    public let id: String
    public let name: String
    public let tagline: String
    public let description: String
    public let category: String
    public let featured: Bool
    public let badge: String
    public let accent: String
    public let iconURL: String?
    public let gradeOverride: String?
    public let gradeNote: String?
    public let homepage: String
    public let source: AppSource

    enum CodingKeys: String, CodingKey {
        case id, name, tagline, description, category, featured, badge, accent, homepage, source
        case iconURL = "icon_url"
        case gradeOverride = "grade_override"
        case gradeNote = "grade_note"
    }

    public init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        id = try c.decode(String.self, forKey: .id)
        name = try c.decode(String.self, forKey: .name)
        tagline = try c.decodeIfPresent(String.self, forKey: .tagline) ?? ""
        description = try c.decodeIfPresent(String.self, forKey: .description) ?? ""
        category = try c.decodeIfPresent(String.self, forKey: .category) ?? "Utilities"
        featured = try c.decodeIfPresent(Bool.self, forKey: .featured) ?? false
        badge = try c.decodeIfPresent(String.self, forKey: .badge) ?? ""
        accent = try c.decodeIfPresent(String.self, forKey: .accent) ?? "#007AFF"
        iconURL = try c.decodeIfPresent(String.self, forKey: .iconURL)
        gradeOverride = try c.decodeIfPresent(String.self, forKey: .gradeOverride)
        gradeNote = try c.decodeIfPresent(String.self, forKey: .gradeNote)
        homepage = try c.decodeIfPresent(String.self, forKey: .homepage) ?? ""
        source = try c.decode(AppSource.self, forKey: .source)
    }

    public init(
        id: String,
        name: String,
        tagline: String = "",
        description: String = "",
        category: String = "Utilities",
        featured: Bool = false,
        badge: String = "",
        accent: String = "#007AFF",
        iconURL: String? = nil,
        gradeOverride: String? = nil,
        gradeNote: String? = nil,
        homepage: String = "",
        source: AppSource
    ) {
        self.id = id
        self.name = name
        self.tagline = tagline
        self.description = description
        self.category = category
        self.featured = featured
        self.badge = badge
        self.accent = accent
        self.iconURL = iconURL
        self.gradeOverride = gradeOverride
        self.gradeNote = gradeNote
        self.homepage = homepage
        self.source = source
    }

    /// Name shown on macOS (prefers `macos_display_name` when present).
    public var macDisplayName: String {
        if case .githubRelease(let gh) = source, let mac = gh.macosDisplayName, !mac.isEmpty {
            return mac
        }
        return name
    }

    public var effectiveBadge: String {
        let t = badge.trimmingCharacters(in: .whitespacesAndNewlines)
        if !t.isEmpty {
            return String(t.prefix(2))
        }
        return macDisplayName.first(where: { $0.isLetter || $0.isNumber }).map { String($0).uppercased() } ?? "?"
    }

    /// Returns true if this catalog entry can be managed on macOS (GitHub Release, Homebrew, or direct download).
    public var supportsMacOS: Bool {
        switch source {
        case .githubRelease:
            return true
        case .winget(let wg):
            return (wg.brewCask?.isEmpty == false)
                || (wg.brewFormula?.isEmpty == false)
                || (wg.macosDirectURL?.isEmpty == false)
        case .homebrew:
            return true
        }
    }

    public var directMacDownload: (url: String, type: DirectArchiveType?, version: String?)? {
        switch source {
        case .winget(let wg):
            guard let url = wg.macosDirectURL, url.hasPrefix("https://") else { return nil }
            return (url, DirectArchiveType.detect(typeHint: wg.macosDirectType, url: url), wg.macosDirectVersion)
        case .homebrew(let hb):
            guard let url = hb.macosDirectURL, url.hasPrefix("https://") else { return nil }
            return (url, DirectArchiveType.detect(typeHint: hb.macosDirectType, url: url), hb.macosDirectVersion)
        case .githubRelease:
            return nil
        }
    }

    public var isGitHub: Bool {
        if case .githubRelease = source { return true }
        return false
    }

    public var isHomebrew: Bool {
        switch source {
        case .homebrew: return true
        case .winget(let wg): return (wg.brewCask?.isEmpty == false) || (wg.brewFormula?.isEmpty == false)
        case .githubRelease: return false
        }
    }

    public var brewIdentifier: (name: String, isCask: Bool)? {
        switch source {
        case .homebrew(let h):
            return (h.packageName, h.isCask)
        case .winget(let wg):
            if let cask = wg.brewCask, !cask.isEmpty { return (cask, true) }
            if let formula = wg.brewFormula, !formula.isEmpty { return (formula, false) }
            return nil
        case .githubRelease:
            return nil
        }
    }

    public static func fromUserGitHub(owner: String, repo: String) -> CatalogApp {
        let o = owner.trimmingCharacters(in: .whitespacesAndNewlines)
        let r = repo.trimmingCharacters(in: .whitespacesAndNewlines)
        let pretty = r
            .split(whereSeparator: { $0 == "-" || $0 == "_" })
            .map { part -> String in
                guard let first = part.first else { return "" }
                return first.uppercased() + part.dropFirst()
            }
            .joined(separator: " ")
        let id = "gh-\(o.lowercased())-\(r.lowercased())"
        return CatalogApp(
            id: id,
            name: pretty,
            tagline: "\(o)/\(r)",
            description: "Custom GitHub release app from \(o)/\(r).",
            category: "Custom",
            badge: String(pretty.prefix(1)).uppercased(),
            accent: "#6366F1",
            homepage: "https://github.com/\(o)/\(r)",
            source: .githubRelease(
                GitHubSource(
                    owner: o,
                    repo: r,
                    macosAssetName: nil,
                    macosAppName: "\(pretty).app",
                    macosDisplayName: pretty,
                    macosBundleId: nil,
                    macosSupportsWaitPid: false
                )
            )
        )
    }

    public static func fromHomebrew(packageName: String, displayName: String, isCask: Bool) -> CatalogApp {
        let pkg = packageName.trimmingCharacters(in: .whitespacesAndNewlines)
        let name = displayName.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty ? pkg : displayName
        return CatalogApp(
            id: "brew-\(isCask ? "cask" : "formula")-\(pkg.lowercased())",
            name: name,
            tagline: "\(isCask ? "Homebrew cask" : "Homebrew formula"): \(pkg)",
            description: "Installed and updated via Homebrew (\(pkg)).",
            category: isCask ? "Apps" : "CLI",
            badge: String(name.prefix(1)).uppercased(),
            accent: "#F59E0B",
            homepage: "",
            source: .homebrew(HomebrewSource(packageName: pkg, isCask: isCask, macosAppName: nil))
        )
    }
}

public struct GitHubSource: Codable, Equatable, Sendable {
    public let owner: String
    public let repo: String
    public let macosAssetName: String?
    public let macosAppName: String?
    public let macosDisplayName: String?
    public let macosBundleId: String?
    public let macosCliName: String?
    public let macosSupportsWaitPid: Bool
    public let sha256: String?

    enum CodingKeys: String, CodingKey {
        case owner, repo, sha256
        case macosAssetName = "macos_asset_name"
        case macosAppName = "macos_app_name"
        case macosDisplayName = "macos_display_name"
        case macosBundleId = "macos_bundle_id"
        case macosCliName = "macos_cli_name"
        case macosSupportsWaitPid = "macos_supports_wait_pid"
    }

    public init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        owner = try c.decode(String.self, forKey: .owner)
        repo = try c.decode(String.self, forKey: .repo)
        macosAssetName = try c.decodeIfPresent(String.self, forKey: .macosAssetName)
        macosAppName = try c.decodeIfPresent(String.self, forKey: .macosAppName)
        macosDisplayName = try c.decodeIfPresent(String.self, forKey: .macosDisplayName)
        macosBundleId = try c.decodeIfPresent(String.self, forKey: .macosBundleId)
        macosCliName = try c.decodeIfPresent(String.self, forKey: .macosCliName)
        macosSupportsWaitPid = try c.decodeIfPresent(Bool.self, forKey: .macosSupportsWaitPid) ?? false
        sha256 = try c.decodeIfPresent(String.self, forKey: .sha256)
    }

    public init(
        owner: String,
        repo: String,
        macosAssetName: String? = nil,
        macosAppName: String? = nil,
        macosDisplayName: String? = nil,
        macosBundleId: String? = nil,
        macosCliName: String? = nil,
        macosSupportsWaitPid: Bool = false,
        sha256: String? = nil
    ) {
        self.owner = owner
        self.repo = repo
        self.macosAssetName = macosAssetName
        self.macosAppName = macosAppName
        self.macosDisplayName = macosDisplayName
        self.macosBundleId = macosBundleId
        self.macosCliName = macosCliName
        self.macosSupportsWaitPid = macosSupportsWaitPid
        self.sha256 = sha256
    }
}

public struct WingetSource: Codable, Equatable, Sendable {
    public let packageId: String
    public let brewCask: String?
    public let brewFormula: String?
    public let macosAppName: String?
    public let macosDirectURL: String?
    public let macosDirectType: String?
    public let macosDirectVersion: String?

    enum CodingKeys: String, CodingKey {
        case packageId = "package_id"
        case brewCask = "brew_cask"
        case brewFormula = "brew_formula"
        case macosAppName = "macos_app_name"
        case macosDirectURL = "macos_direct_url"
        case macosDirectType = "macos_direct_type"
        case macosDirectVersion = "macos_direct_version"
    }
}

public struct HomebrewSource: Codable, Equatable, Sendable {
    public let packageName: String
    public let isCask: Bool
    public let macosAppName: String?
    public let macosDirectURL: String?
    public let macosDirectType: String?
    public let macosDirectVersion: String?

    enum CodingKeys: String, CodingKey {
        case packageName = "package_name"
        case isCask = "is_cask"
        case macosAppName = "macos_app_name"
        case macosDirectURL = "macos_direct_url"
        case macosDirectType = "macos_direct_type"
        case macosDirectVersion = "macos_direct_version"
    }

    public init(
        packageName: String,
        isCask: Bool,
        macosAppName: String? = nil,
        macosDirectURL: String? = nil,
        macosDirectType: String? = nil,
        macosDirectVersion: String? = nil
    ) {
        self.packageName = packageName
        self.isCask = isCask
        self.macosAppName = macosAppName
        self.macosDirectURL = macosDirectURL
        self.macosDirectType = macosDirectType
        self.macosDirectVersion = macosDirectVersion
    }
}

public enum AppSource: Codable, Equatable, Sendable {
    case githubRelease(GitHubSource)
    case winget(WingetSource)
    case homebrew(HomebrewSource)

    enum CodingKeys: String, CodingKey {
        case type
    }

    public init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        let type = try c.decode(String.self, forKey: .type)
        switch type {
        case "github_release":
            self = .githubRelease(try GitHubSource(from: decoder))
        case "winget":
            self = .winget(try WingetSource(from: decoder))
        case "homebrew":
            self = .homebrew(try HomebrewSource(from: decoder))
        default:
            throw DecodingError.dataCorruptedError(forKey: .type, in: c, debugDescription: "Unknown source type: \(type)")
        }
    }

    public func encode(to encoder: Encoder) throws {
        var c = encoder.container(keyedBy: CodingKeys.self)
        switch self {
        case .githubRelease(let gh):
            try c.encode("github_release", forKey: .type)
            try gh.encode(to: encoder)
        case .winget(let wg):
            try c.encode("winget", forKey: .type)
            try wg.encode(to: encoder)
        case .homebrew(let hb):
            try c.encode("homebrew", forKey: .type)
            try hb.encode(to: encoder)
        }
    }
}

public enum CatalogLoader {
    public static func parse(_ data: Data) throws -> Catalog {
        let catalog = try JSONDecoder().decode(Catalog.self, from: data)
        guard catalog.schemaVersion == 1 else {
            throw NSError(
                domain: "MacAppManager",
                code: 1,
                userInfo: [NSLocalizedDescriptionKey: "Unsupported catalog schema_version: \(catalog.schemaVersion)"]
            )
        }
        var seen = Set<String>()
        for app in catalog.apps {
            let key = app.id.lowercased()
            if seen.contains(key) {
                throw NSError(
                    domain: "MacAppManager",
                    code: 2,
                    userInfo: [NSLocalizedDescriptionKey: "Duplicate catalog id: \(app.id)"]
                )
            }
            seen.insert(key)
        }
        return catalog
    }

    public static func parseRepoSpec(_ raw: String) -> (owner: String, repo: String)? {
        var trimmed = raw.trimmingCharacters(in: .whitespacesAndNewlines)
        while trimmed.hasSuffix("/") { trimmed.removeLast() }
        if trimmed.hasSuffix(".git") {
            trimmed = String(trimmed.dropLast(4))
        }
        if trimmed.hasPrefix("https://github.com/") {
            trimmed = String(trimmed.dropFirst("https://github.com/".count))
        } else if trimmed.hasPrefix("http://github.com/") {
            trimmed = String(trimmed.dropFirst("http://github.com/".count))
        }
        let parts = trimmed.split(separator: "/").map(String.init)
        guard parts.count >= 2, !parts[0].isEmpty, !parts[1].isEmpty,
              !parts[0].contains(" "), !parts[1].contains(" ") else {
            return nil
        }
        return (parts[0], parts[1])
    }

    public static func merge(base: [CatalogApp], custom: [CatalogApp]) -> [CatalogApp] {
        var out = base.filter(\.supportsMacOS)
        for item in custom where item.supportsMacOS {
            let dup = out.contains { existing in
                if existing.id.caseInsensitiveCompare(item.id) == .orderedSame { return true }
                if case .githubRelease(let a) = existing.source,
                   case .githubRelease(let b) = item.source {
                    return a.owner.caseInsensitiveCompare(b.owner) == .orderedSame
                        && a.repo.caseInsensitiveCompare(b.repo) == .orderedSame
                }
                if let a = existing.brewIdentifier, let b = item.brewIdentifier {
                    return a.isCask == b.isCask && a.name.caseInsensitiveCompare(b.name) == .orderedSame
                }
                return false
            }
            if !dup { out.append(item) }
        }
        return out
    }

    public static func bundledCatalog() -> Catalog {
        Catalog(
            schemaVersion: 1,
            name: "Kertik-Creative App Catalog",
            apps: [
                CatalogApp(
                    id: "rust-explorer",
                    name: "Rust Explorer",
                    tagline: "Fast native file explorer",
                    description: "Tabbed native file explorer with instant search, previews, and LAN sharing.",
                    category: "Utilities",
                    featured: true,
                    badge: "E",
                    accent: "#0078D4",
                    homepage: "https://github.com/Kertik-Creative/rust-explorer",
                    source: .githubRelease(
                        GitHubSource(
                            owner: "Kertik-Creative",
                            repo: "rust-explorer",
                            macosAssetName: "mac-explorer-setup",
                            macosAppName: "Mac Explorer.app",
                            macosDisplayName: "Mac Explorer",
                            macosBundleId: "com.macostools.MacExplorer",
                            macosSupportsWaitPid: false
                        )
                    )
                ),
                CatalogApp(
                    id: "rust-notepad",
                    name: "Rust Notepad",
                    tagline: "Minimalist native text editor",
                    description: "Lightweight tabbed text editor with large-file support.",
                    category: "Productivity",
                    featured: true,
                    badge: "N",
                    accent: "#0F7B6C",
                    homepage: "https://github.com/Kertik-Creative/rust-notepad",
                    source: .githubRelease(
                        GitHubSource(
                            owner: "Kertik-Creative",
                            repo: "rust-notepad",
                            macosAssetName: "mac-notepad-setup",
                            macosAppName: "Mac Notepad.app",
                            macosDisplayName: "Mac Notepad",
                            macosBundleId: "com.macostools.MacNotepad",
                            macosSupportsWaitPid: false
                        )
                    )
                ),
                CatalogApp(
                    id: "rust-snip",
                    name: "Rust Snip",
                    tagline: "Screen capture, annotations, and OCR",
                    description: "Fast screen capture utility with native annotation tools and OCR.",
                    category: "Utilities",
                    featured: true,
                    badge: "S",
                    accent: "#C2410C",
                    homepage: "https://github.com/Kertik-Creative/rust-snip",
                    source: .githubRelease(
                        GitHubSource(
                            owner: "Kertik-Creative",
                            repo: "rust-snip",
                            macosAssetName: "mac-snip-setup",
                            macosAppName: "Mac Snip.app",
                            macosDisplayName: "Mac Snip",
                            macosBundleId: "com.macostools.MacSnip",
                            macosSupportsWaitPid: false
                        )
                    )
                ),
                CatalogApp(
                    id: "rust-app-manager",
                    name: "Rust App Manager",
                    tagline: "Kertik-Creative app hub & updater",
                    description: "Native Creative Cloud-style manager for Kertik-Creative apps and Homebrew.",
                    category: "Utilities",
                    badge: "M",
                    accent: "#5B5FC7",
                    homepage: "https://github.com/Kertik-Creative/rust-app-manager",
                    source: .githubRelease(
                        GitHubSource(
                            owner: "Kertik-Creative",
                            repo: "rust-app-manager",
                            macosAssetName: "mac-app-manager-setup",
                            macosAppName: "Mac App Manager.app",
                            macosDisplayName: "Mac App Manager",
                            macosBundleId: "com.macostools.MacAppManager",
                            macosSupportsWaitPid: true
                        )
                    )
                ),
                CatalogApp(
                    id: "diffmap",
                    name: "diffmap",
                    tagline: "Blast-radius diff maps & MCP server",
                    description: "Deterministic blast-radius review maps and token-budgeted git diff compression.",
                    category: "Developer",
                    featured: true,
                    badge: "dm",
                    accent: "#1E293B",
                    iconURL: "https://raw.githubusercontent.com/Kertik-Creative/rust-app-manager/main/icons/diffmap.png",
                    homepage: "https://github.com/Kertik-Creative/diffmap",
                    source: .githubRelease(
                        GitHubSource(
                            owner: "Kertik-Creative",
                            repo: "diffmap",
                            macosAssetName: "diffmap-x86_64-apple-darwin.tar.gz",
                            macosDisplayName: "diffmap",
                            macosCliName: "diffmap"
                        )
                    )
                ),
                CatalogApp(
                    id: "git",
                    name: "Git",
                    tagline: "Distributed version control",
                    description: "Git CLI managed via Homebrew.",
                    category: "Developer",
                    badge: "G",
                    accent: "#F05032",
                    homepage: "https://git-scm.com",
                    source: .homebrew(HomebrewSource(packageName: "git", isCask: false, macosAppName: nil))
                ),
                CatalogApp(
                    id: "vscode",
                    name: "Visual Studio Code",
                    tagline: "Extensible code editor",
                    description: "Microsoft's lightweight source code editor managed via Homebrew cask or direct .zip.",
                    category: "Developer",
                    badge: "VS",
                    accent: "#007ACC",
                    homepage: "https://code.visualstudio.com",
                    source: .homebrew(HomebrewSource(
                        packageName: "visual-studio-code",
                        isCask: true,
                        macosAppName: "Visual Studio Code.app",
                        macosDirectURL: "https://update.code.visualstudio.com/latest/darwin/stable",
                        macosDirectType: "zip"
                    ))
                ),
                CatalogApp(
                    id: "vlc",
                    name: "VLC Media Player",
                    tagline: "Universal media player",
                    description: "Cross-platform open-source multimedia player managed via Homebrew cask or direct Intel .dmg.",
                    category: "Media",
                    badge: "V",
                    accent: "#EA580C",
                    homepage: "https://www.videolan.org/vlc/",
                    source: .homebrew(HomebrewSource(
                        packageName: "vlc",
                        isCask: true,
                        macosAppName: "VLC.app",
                        macosDirectURL: "https://download.videolan.org/pub/videolan/vlc/3.0.21/macosx/vlc-3.0.21-intel64.dmg",
                        macosDirectType: "dmg",
                        macosDirectVersion: "3.0.21"
                    ))
                ),
            ]
        )
    }
}
