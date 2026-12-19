import Foundation

public struct SemVer: Comparable, Equatable, Sendable {
    public let major: Int
    public let minor: Int
    public let patch: Int

    public init(major: Int, minor: Int, patch: Int) {
        self.major = major
        self.minor = minor
        self.patch = patch
    }

    public static func < (lhs: SemVer, rhs: SemVer) -> Bool {
        if lhs.major != rhs.major { return lhs.major < rhs.major }
        if lhs.minor != rhs.minor { return lhs.minor < rhs.minor }
        return lhs.patch < rhs.patch
    }

    /// Parses `"v0.3.0"`, `"1.2"`, or prefixed macOS release tags such as
    /// `"rust-explorer-macos-feat-v0.3.0"`.
    public static func parse(_ raw: String) -> SemVer? {
        let trimmed = raw.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmed.isEmpty else { return nil }

        // If tag has a prefix before `-vX.Y.Z`, slice from the trailing version marker.
        let candidate: String
        if let regex = try? NSRegularExpression(pattern: #"[vV]?\d+\.\d+(?:\.\d+)?(?=[-+\s]|$)"#),
           let last = regex.matches(in: trimmed, range: NSRange(trimmed.startIndex..., in: trimmed)).last,
           let range = Range(last.range, in: trimmed) {
            candidate = String(trimmed[range])
        } else {
            candidate = trimmed
        }

        let noPrefix = candidate.drop(while: { $0 == "v" || $0 == "V" })
        let core = noPrefix.split(whereSeparator: { $0 == "-" || $0 == "+" }).first.map(String.init) ?? ""
        let parts = core.split(separator: ".")
        guard (1...3).contains(parts.count), let major = Int(parts[0]) else {
            return nil
        }
        let minor = parts.count >= 2 ? Int(parts[1]) : 0
        let patch = parts.count >= 3 ? Int(parts[2]) : 0
        guard let m = minor, let p = patch else { return nil }
        return SemVer(major: major, minor: m, patch: p)
    }

    public static func isNewer(current: String, remoteTag: String) -> Bool {
        guard let cur = parse(current), let rem = parse(remoteTag) else {
            return false
        }
        if rem != cur {
            return rem > cur
        }
        let curCore = current.split(separator: "+").first.map(String.init) ?? current
        let remCore = remoteTag.split(separator: "+").first.map(String.init) ?? remoteTag
        let curIsPre = curCore.range(of: #"\d+\.\d+(\.\d+)?-(alpha|beta|rc)"#, options: [.regularExpression, .caseInsensitive]) != nil
        let remIsPre = remCore.range(of: #"\d+\.\d+(\.\d+)?-(alpha|beta|rc)"#, options: [.regularExpression, .caseInsensitive]) != nil
        return curIsPre && !remIsPre
    }

    public static func displayTag(_ raw: String) -> String {
        guard let ver = parse(raw) else {
            return raw.trimmingCharacters(in: .whitespacesAndNewlines)
        }
        return "v\(ver.major).\(ver.minor).\(ver.patch)"
    }
}
