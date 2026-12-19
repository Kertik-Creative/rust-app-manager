import CryptoKit
import Foundation

public struct ReleaseInfo: Codable, Equatable, Sendable {
    public let tagName: String
    public let name: String
    public let htmlURL: String
    public let assetName: String?
    public let downloadURL: String?
    public let sizeBytes: Int64?
    public let sha256: String?
    public let body: String

    public init(
        tagName: String,
        name: String,
        htmlURL: String,
        assetName: String?,
        downloadURL: String?,
        sizeBytes: Int64?,
        sha256: String?,
        body: String
    ) {
        self.tagName = tagName
        self.name = name
        self.htmlURL = htmlURL
        self.assetName = assetName
        self.downloadURL = downloadURL
        self.sizeBytes = sizeBytes
        self.sha256 = sha256
        self.body = body
    }
}

private struct GhAsset: Decodable {
    let name: String
    let browserDownloadURL: String
    let size: Int64
    let digest: String?

    enum CodingKeys: String, CodingKey {
        case name, size, digest
        case browserDownloadURL = "browser_download_url"
    }
}

private struct GhRelease: Decodable {
    let tagName: String
    let name: String?
    let htmlURL: String?
    let body: String?
    let draft: Bool?
    let prerelease: Bool?
    let assets: [GhAsset]?

    enum CodingKeys: String, CodingKey {
        case name, body, draft, prerelease, assets
        case tagName = "tag_name"
        case htmlURL = "html_url"
    }
}

public enum GitHubReleases {
    public static func releasesListURL(owner: String, repo: String) -> URL? {
        URL(string: "https://api.github.com/repos/\(owner)/\(repo)/releases?per_page=15")
    }

    public static func releasesPageURL(owner: String, repo: String) -> String {
        "https://github.com/\(owner)/\(repo)/releases"
    }

    /// Parses `/releases?per_page=15` and selects the newest non-draft, non-prerelease
    /// release that includes a macOS installer asset (skipping Windows-only releases).
    public static func parseReleasesJSON(_ data: Data, source: GitHubSource) throws -> ReleaseInfo {
        let list = try JSONDecoder().decode([GhRelease].self, from: data)
        for rel in list {
            if (rel.draft ?? false) || (rel.prerelease ?? false) || rel.tagName.trimmingCharacters(in: .whitespaces).isEmpty {
                continue
            }
            if let asset = pickMacAsset(rel.assets ?? [], source: source) {
                let sha = source.sha256 ?? extractSHA256(asset.digest)
                let html = (rel.htmlURL?.hasPrefix("https://") == true) ? rel.htmlURL! : releasesPageURL(owner: source.owner, repo: source.repo)
                return ReleaseInfo(
                    tagName: rel.tagName,
                    name: (rel.name?.isEmpty == false) ? rel.name! : rel.tagName,
                    htmlURL: html,
                    assetName: asset.name,
                    downloadURL: asset.browserDownloadURL,
                    sizeBytes: asset.size,
                    sha256: sha,
                    body: rel.body ?? ""
                )
            }
        }
        throw NSError(
            domain: "MacAppManager",
            code: 404,
            userInfo: [NSLocalizedDescriptionKey: "No published macOS installer release found on GitHub."]
        )
    }

    private static func pickMacAsset(_ assets: [GhAsset], source: GitHubSource) -> GhAsset? {
        let httpsAssets = assets.filter { $0.browserDownloadURL.hasPrefix("https://") }
        // 1. Exact configured macOS setup binary name.
        if let exact = source.macosAssetName, !exact.isEmpty {
            if let match = httpsAssets.first(where: { $0.name.caseInsensitiveCompare(exact) == .orderedSame }) {
                return match
            }
        }
        // 2. Standalone mac-*-setup binary.
        if let match = httpsAssets.first(where: {
            let low = $0.name.lowercased()
            return low.hasPrefix("mac-") && low.hasSuffix("-setup")
        }) {
            return match
        }
        // 3. CLI tarball or Installer .pkg fallback.
        return httpsAssets.first(where: { $0.name.lowercased().hasSuffix(".pkg") })
            ?? httpsAssets.first(where: {
                let low = $0.name.lowercased()
                return (low.contains("darwin") || low.contains("macos")) && low.hasSuffix(".tar.gz")
            })
    }

    private static func extractSHA256(_ digest: String?) -> String? {
        guard let raw = digest?.trimmingCharacters(in: .whitespacesAndNewlines) else { return nil }
        let hex: String
        if raw.lowercased().hasPrefix("sha256:") {
            hex = String(raw.dropFirst(7))
        } else {
            return nil
        }
        guard hex.count == 64, hex.allSatisfy({ $0.isHexDigit }) else { return nil }
        return hex.lowercased()
    }

    public static func sha256File(at url: URL) throws -> String {
        let data = try Data(contentsOf: url, options: .mappedIfSafe)
        let digest = SHA256.hash(data: data)
        return digest.map { String(format: "%02x", $0) }.joined()
    }
}
