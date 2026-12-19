import Foundation

public struct SystemUpdate: Equatable, Sendable {
    public let label: String
    public let title: String
    public let version: String
    public let size: String
    public let recommended: Bool
    public let requiresRestart: Bool

    public init(
        label: String,
        title: String,
        version: String,
        size: String,
        recommended: Bool = false,
        requiresRestart: Bool = false
    ) {
        self.label = label
        self.title = title
        self.version = version
        self.size = size
        self.recommended = recommended
        self.requiresRestart = requiresRestart
    }
}

public enum SystemUpdates {
    /// Parses output of `/usr/sbin/softwareupdate --list`.
    /// Handles both legacy and modern macOS output formats.
    public static func parseListOutput(_ output: String) -> [SystemUpdate] {
        let lines = output.components(separatedBy: .newlines)
        var updates: [SystemUpdate] = []
        var currentLabel: String? = nil

        for raw in lines {
            let trimmed = raw.trimmingCharacters(in: .whitespaces)
            if trimmed.isEmpty { continue }

            if trimmed.hasPrefix("* Label:") {
                currentLabel = String(trimmed.dropFirst("* Label:".count)).trimmingCharacters(in: .whitespaces)
                continue
            }
            if trimmed.hasPrefix("* ") && currentLabel == nil {
                currentLabel = String(trimmed.dropFirst(2)).trimmingCharacters(in: .whitespaces)
                continue
            }

            if let label = currentLabel, trimmed.hasPrefix("Title:") {
                let body = String(trimmed.dropFirst("Title:".count))
                var title = label
                var version = ""
                var size = ""
                let recommended = body.localizedCaseInsensitiveContains("recommended")
                let requiresRestart = body.localizedCaseInsensitiveContains("action: restart")

                for part in body.components(separatedBy: ",") {
                    let p = part.trimmingCharacters(in: .whitespaces)
                    if p.hasPrefix("Version:") {
                        version = String(p.dropFirst("Version:".count)).trimmingCharacters(in: .whitespaces)
                    } else if p.hasPrefix("Size:") {
                        size = String(p.dropFirst("Size:".count)).trimmingCharacters(in: .whitespaces)
                    } else if p.hasPrefix("Action:") || p.caseInsensitiveCompare("recommended") == .orderedSame {
                        continue
                    } else if !p.isEmpty && title == label {
                        title = p
                    }
                }
                updates.append(
                    SystemUpdate(
                        label: label,
                        title: title,
                        version: version,
                        size: size,
                        recommended: recommended,
                        requiresRestart: requiresRestart
                    )
                )
                currentLabel = nil
            }
        }
        return updates
    }
}
