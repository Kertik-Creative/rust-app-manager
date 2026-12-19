import Foundation

public enum DirectArchiveType: String, Sendable {
    case zip
    case dmg
    case pkg

    public static func detect(typeHint: String?, url: String) -> DirectArchiveType? {
        if let hint = typeHint?.trimmingCharacters(in: .whitespacesAndNewlines).lowercased(),
           let parsed = DirectArchiveType(rawValue: hint) {
            return parsed
        }
        let low = url.lowercased()
        if low.hasSuffix(".zip") { return .zip }
        if low.hasSuffix(".dmg") { return .dmg }
        if low.hasSuffix(".pkg") { return .pkg }
        return nil
    }
}

public enum DirectInstaller {
    /// Extracts the mounted volume path(s) from `hdiutil attach -plist` output.
    public static func parseMountPoints(plistData: Data) -> [String] {
        guard let root = try? PropertyListSerialization.propertyList(from: plistData, format: nil) as? [String: Any],
              let entities = root["system-entities"] as? [[String: Any]] else {
            return []
        }
        return entities.compactMap { $0["mount-point"] as? String }.filter { !$0.isEmpty }
    }

    /// Finds the first `.app` bundle directly inside a folder (or one level deep).
    public static func findAppBundle(in directory: URL) -> URL? {
        let fm = FileManager.default
        guard let items = try? fm.contentsOfDirectory(at: directory, includingPropertiesForKeys: nil, options: [.skipsHiddenFiles]) else {
            return nil
        }
        if let direct = items.first(where: { $0.pathExtension.lowercased() == "app" }) {
            return direct
        }
        for sub in items {
            var isDir: ObjCBool = false
            if fm.fileExists(atPath: sub.path, isDirectory: &isDir), isDir.boolValue,
               let nested = try? fm.contentsOfDirectory(at: sub, includingPropertiesForKeys: nil, options: [.skipsHiddenFiles]),
               let found = nested.first(where: { $0.pathExtension.lowercased() == "app" }) {
                return found
            }
        }
        return nil
    }
}
