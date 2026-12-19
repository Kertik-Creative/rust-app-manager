import Foundation

public struct AppGrade: Equatable, Sendable {
    public let letter: String
    public let score: Int
    public let hexColor: String
    public let reasons: [String]
}

public enum AppGrading {
    public static func compute(
        isInstalled: Bool,
        unknownVersion: Bool,
        hasUpdate: Bool,
        isFailed: Bool,
        hasReleaseOrPackage: Bool,
        hasSHA256: Bool,
        isManagedPackage: Bool,
        hasIcon: Bool,
        hasHomepage: Bool,
        supportsWaitPid: Bool,
        gradeOverride: String? = nil,
        gradeNote: String? = nil
    ) -> AppGrade {
        if let raw = gradeOverride?.trimmingCharacters(in: .whitespacesAndNewlines) {
            let mapped: (String, Int, String)?
            switch raw {
            case "A+": mapped = ("A+", 98, "#16A34A")
            case "A":  mapped = ("A", 90, "#16A34A")
            case "B":  mapped = ("B", 78, "#0284C7")
            case "C":  mapped = ("C", 60, "#D97706")
            case "D":  mapped = ("D", 35, "#DC2626")
            default:   mapped = nil
            }
            if let (letter, score, hex) = mapped {
                var reasons = ["Catalog override: \(letter)"]
                if let note = gradeNote?.trimmingCharacters(in: .whitespacesAndNewlines), !note.isEmpty {
                    reasons.append("Note: \(note)")
                }
                return AppGrade(letter: letter, score: score, hexColor: hex, reasons: reasons)
            }
        }

        var score = 50
        var reasons = ["Base catalog score: 50"]

        if isFailed {
            score -= 25
            reasons.append("-25 Last install/update failed")
        } else if hasUpdate {
            score -= 10
            reasons.append("-10 Update pending")
        } else if isInstalled {
            if unknownVersion {
                score += 5
                reasons.append("+5 Installed (unknown version)")
            } else {
                score += 20
                reasons.append("+20 Up to date & installed")
            }
        } else if hasReleaseOrPackage {
            score += 12
            reasons.append("+12 Ready to install")
        } else {
            score -= 5
            reasons.append("-5 No platform release asset yet")
        }

        if hasSHA256 {
            score += 15
            reasons.append("+15 SHA-256 checksum verified")
        } else if isManagedPackage {
            score += 10
            reasons.append("+10 Managed package source")
        }

        if hasIcon && hasHomepage {
            score += 10
            reasons.append("+10 Icon & homepage metadata")
        } else if hasIcon || hasHomepage {
            score += 5
            reasons.append("+5 Partial metadata")
        }

        if supportsWaitPid {
            score += 5
            reasons.append("+5 Seamless self-restart updates (--wait-pid)")
        }

        let finalScore = max(0, min(100, score))
        let letter: String
        let hexColor: String
        switch finalScore {
        case 95...100: (letter, hexColor) = ("A+", "#16A34A")
        case 85...94:  (letter, hexColor) = ("A", "#16A34A")
        case 70...84:  (letter, hexColor) = ("B", "#0284C7")
        case 50...69:  (letter, hexColor) = ("C", "#D97706")
        default:       (letter, hexColor) = ("D", "#DC2626")
        }
        return AppGrade(letter: letter, score: finalScore, hexColor: hexColor, reasons: reasons)
    }
}
