import Foundation
import MacAppManagerCore

private var passed = 0
private var failed = 0

private func expect(_ condition: Bool, _ message: String) {
    if condition {
        passed += 1
        print("PASS: \(message)")
    } else {
        failed += 1
        fputs("FAIL: \(message)\n", stderr)
    }
}

// 1. SemVer (including macOS-prefixed release tags)
expect(SemVer.parse("v0.3.0") == SemVer(major: 0, minor: 3, patch: 0), "parses v0.3.0")
expect(SemVer.parse("rust-explorer-macos-feat-v0.3.0") == SemVer(major: 0, minor: 3, patch: 0), "parses prefixed macOS tag")
expect(SemVer.isNewer(current: "0.1.0", remoteTag: "rust-notepad-macos-feat-v0.2.0"), "detects newer prefixed tag")
expect(!SemVer.isNewer(current: "0.3.0", remoteTag: "rust-explorer-macos-feat-v0.3.0"), "equal prefixed tag is not newer")
expect(SemVer.isNewer(current: "0.3.0-rc1", remoteTag: "0.3.0"), "stable beats prerelease")

// 2. Catalog parsing & merge
let bundled = CatalogLoader.bundledCatalog()
expect(bundled.apps.contains { $0.id == "rust-explorer" }, "bundled catalog contains rust-explorer")
expect(CatalogLoader.parseRepoSpec("https://github.com/Kertik-Creative/rust-snip.git/")?.repo == "rust-snip", "parses GitHub URL")
let merged = CatalogLoader.merge(
    base: bundled.apps,
    custom: [CatalogApp.fromUserGitHub(owner: "kertik-creative", repo: "RUST-EXPLORER")]
)
expect(merged.count == bundled.apps.filter(\.supportsMacOS).count, "merge deduplicates same GitHub repo")

// 3. GitHub Releases selects macOS asset and skips Windows-only release
let mixedReleases = """
[
  {
    "tag_name": "v0.4.0",
    "draft": false,
    "prerelease": false,
    "assets": [
      {"name": "rust-explorer-setup.exe", "browser_download_url": "https://example.com/win.exe", "size": 100}
    ]
  },
  {
    "tag_name": "rust-explorer-macos-feat-v0.3.0",
    "draft": false,
    "prerelease": false,
    "assets": [
      {"name": "Mac.Explorer.Installer.pkg", "browser_download_url": "https://example.com/mac.pkg", "size": 200},
      {"name": "mac-explorer-setup", "browser_download_url": "https://example.com/mac-setup", "size": 300, "digest": "sha256:0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef"}
    ]
  }
]
""".data(using: .utf8)!
let ghSource = GitHubSource(owner: "Kertik-Creative", repo: "rust-explorer", macosAssetName: "mac-explorer-setup")
if let parsed = try? GitHubReleases.parseReleasesJSON(mixedReleases, source: ghSource) {
    expect(parsed.tagName == "rust-explorer-macos-feat-v0.3.0", "picks macOS release over Windows-only release")
    expect(parsed.assetName == "mac-explorer-setup", "prefers mac-explorer-setup over .pkg")
    expect(parsed.sha256?.count == 64, "extracts sha256 digest")
} else {
    expect(false, "failed to parse mixed releases JSON")
}

// 4. Homebrew parsing
let listOut = """
git 2.48.0
node 22.12.0
"""
let versions = Homebrew.parseListVersions(listOut, isCask: false)
expect(versions["git"] == "2.48.0", "parses brew list --versions")

let outdatedJSON = """
{
  "formulae": [{"name": "git", "current_version": "2.49.0"}],
  "casks": [{"name": "vlc", "current_version": "3.0.21"}]
}
""".data(using: .utf8)!
let outdated = Homebrew.parseOutdatedJSON(outdatedJSON)
expect(outdated.formulae["git"] == "2.49.0" && outdated.casks["vlc"] == "3.0.21", "parses brew outdated --json=v2")

let searchOut = """
==> Formulae
ripgrep    ripgrep-all
==> Casks
firefox    visual-studio-code
"""
let searchRows = Homebrew.parseSearchOutput(searchOut)
expect(searchRows.count == 4 && searchRows[2].isCask && searchRows[2].name == "firefox", "parses brew search output")

// 5. JobQueue self-update always last
var q = JobQueue()
q.enqueue(QueuedJob(appId: "rust-app-manager", appName: "Mac App Manager", kind: .update, fromBatch: true, isSelfUpdate: true))
q.enqueue(QueuedJob(appId: "rust-explorer", appName: "Mac Explorer", kind: .update, fromBatch: true, isSelfUpdate: false))
expect(q.popNext()?.appId == "rust-explorer", "runs normal updates before self-update")
expect(q.contains("rust-explorer"), "contains active job")
expect(q.contains("rust-app-manager"), "contains pending job")
q.finishActive(failed: true)
expect(!q.contains("rust-explorer"), "no longer contains finished job")
expect(q.shouldPauseSelfUpdate, "pauses self-update after batch failure")

// 6. macOS softwareupdate --list parsing
let swuOutput = """
Software Update Tool

Finding available software
Software Update found the following new or updated software:
* Label: Command Line Tools for Xcode-16.2
\tTitle: Command Line Tools for Xcode, Version: 16.2, Size: 742123K, Recommended: YES,
* Label: macOS Update-26.7.5
\tTitle: macOS 26.7.5, Version: 26.7.5, Size: 2140000K, Recommended: YES, Action: restart,
"""
let sysUpdates = SystemUpdates.parseListOutput(swuOutput)
expect(sysUpdates.count == 2, "parses two softwareupdate entries")
expect(sysUpdates[0].label == "Command Line Tools for Xcode-16.2" && sysUpdates[0].version == "16.2", "parses CLT label and version")
expect(sysUpdates[1].requiresRestart, "detects restart action")
expect(SystemUpdates.parseListOutput("No new software available.").isEmpty, "handles no updates available")

// 7. Direct macOS archive & DMG plist parsing (Homebrew-free mode)
expect(DirectArchiveType.detect(typeHint: "zip", url: "https://update.code.visualstudio.com/latest/darwin/stable") == .zip, "detects zip from hint")
expect(DirectArchiveType.detect(typeHint: nil, url: "https://download.videolan.org/vlc.dmg") == .dmg, "detects dmg from extension")
let sampleHdiutilPlist = """
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict><key>system-entities</key><array>
  <dict><key>mount-point</key><string>/Volumes/VLC media player</string></dict>
</array></dict></plist>
""".data(using: .utf8)!
expect(DirectInstaller.parseMountPoints(plistData: sampleHdiutilPlist) == ["/Volumes/VLC media player"], "parses hdiutil mount point")

// 8. Grading system
let topGrade = AppGrading.compute(
    isInstalled: true, unknownVersion: false, hasUpdate: false, isFailed: false,
    hasReleaseOrPackage: true, hasSHA256: true, isManagedPackage: false,
    hasIcon: true, hasHomepage: true, supportsWaitPid: true
)
expect(topGrade.letter == "A+" && topGrade.score == 100, "perfect app grades A+ (100)")
let failGrade = AppGrading.compute(
    isInstalled: false, unknownVersion: false, hasUpdate: false, isFailed: true,
    hasReleaseOrPackage: false, hasSHA256: false, isManagedPackage: false,
    hasIcon: false, hasHomepage: false, supportsWaitPid: false
)
expect(failGrade.letter == "D" && failGrade.score < 50, "failed app grades D")
let overrideGrade = AppGrading.compute(
    isInstalled: false, unknownVersion: false, hasUpdate: false, isFailed: true,
    hasReleaseOrPackage: false, hasSHA256: false, isManagedPackage: false,
    hasIcon: false, hasHomepage: false, supportsWaitPid: false,
    gradeOverride: "A+", gradeNote: "Curated pick"
)
expect(overrideGrade.letter == "A+" && overrideGrade.score == 98 && overrideGrade.reasons.contains("Note: Curated pick"), "honors grade_override and grade_note")

// 8. MacPorts & Cargo (Intel Mac alternatives to Homebrew)
let portInstalled = """
The following ports are currently installed:
  ripgrep @14.1.0_0
  ripgrep @14.1.1_0 (active)
  jq @1.7.1_0 (active)
"""
let parsedPorts = MacPorts.parseInstalledOutput(portInstalled)
expect(parsedPorts["ripgrep"] == "14.1.1" && parsedPorts["jq"] == "1.7.1", "parses MacPorts installed output preferring active")

let portOutdated = """
The following installed ports are outdated:
jq                             1.7.0_0 < 1.7.1_0
"""
expect(MacPorts.parseOutdatedOutput(portOutdated)["jq"] == "1.7.1", "parses MacPorts outdated output")

let portSearch = "ripgrep\t14.1.1\ttextproc\tFast line-oriented search tool\n"
let portResults = MacPorts.parseSearchOutput(portSearch)
expect(portResults.count == 1 && portResults[0].name == "ripgrep" && portResults[0].version == "14.1.1", "parses MacPorts search line")
expect(MacPorts.mappedPortName(for: "7zip", formula: "sevenzip") == "7zip", "maps 7zip to MacPorts 7zip port instead of sevenzip")

let obsCatalogJSON = """
{
  "schema_version": 1,
  "name": "Test",
  "apps": [
    {
      "id": "obs",
      "name": "OBS Studio",
      "source": {
        "type": "winget",
        "package_id": "OBSProject.OBSStudio",
        "brew_cask": "obs",
        "macos_app_name": "OBS.app",
        "macos_direct_url": "https://github.com/obsproject/obs-studio/releases/download/33.0.3/OBS-Studio-33.0.3-macOS-Intel.dmg",
        "macos_direct_type": "dmg",
        "macos_direct_version": "33.0.3"
      }
    }
  ]
}
""".data(using: .utf8)!
if let parsedObs = try? CatalogLoader.parse(obsCatalogJSON),
   let obsApp = parsedObs.apps.first,
   let direct = obsApp.directMacDownload {
    expect(direct.type == .dmg && direct.version == "33.0.3" && direct.url.hasPrefix("https://"), "obs decodes direct HTTPS dmg download")
} else {
    expect(false, "obs failed to decode direct HTTPS dmg download")
}

let cargoList = """
ripgrep v14.1.1:
    rg
fd-find v10.2.0:
    fd
"""
let parsedCargo = CargoPackages.parseInstalledList(cargoList)
expect(parsedCargo["ripgrep"] == "14.1.1" && parsedCargo["fd-find"] == "10.2.0", "parses cargo install --list")
expect(CargoPackages.mappedCrateName(for: "fd", formula: "fd") == "fd-find", "maps fd to fd-find crate")

let cratesJSON = """
{"crates": [{"name": "ripgrep", "max_stable_version": "14.1.1", "max_version": "14.1.1"}]}
""".data(using: .utf8)!
let cratesResults = CargoPackages.parseCratesSearchJSON(cratesJSON)
expect(cratesResults.count == 1 && cratesResults[0].name == "ripgrep" && cratesResults[0].version == "14.1.1", "parses crates.io search JSON")

// 9. CrashReports scanning & GitHub issue URL generation
let tmpCrash = FileManager.default.temporaryDirectory.appendingPathComponent("kertik_crash_test_\(UUID().uuidString)", isDirectory: true)
let tmpDiag = FileManager.default.temporaryDirectory.appendingPathComponent("kertik_diag_test_\(UUID().uuidString)", isDirectory: true)
try? FileManager.default.createDirectory(at: tmpCrash, withIntermediateDirectories: true)
try? FileManager.default.createDirectory(at: tmpDiag, withIntermediateDirectories: true)
let samplePanic = """
{
  "app_id": "rustnote",
  "app_name": "RustNote",
  "version": "0.1.3",
  "repo": "Kertik-Creative/rustnote",
  "timestamp": "2026-12-21T09:30:00Z",
  "os": "macos",
  "arch": "x86_64",
  "thread": "main",
  "message": "simulated panic",
  "location": "src/main.rs:10:1",
  "backtrace": "0: main",
  "reviewed": false
}
""".data(using: .utf8)!
try? samplePanic.write(to: tmpCrash.appendingPathComponent("rustnote-test.json"))
let scanned = CrashReporter.scanAllReports(crashDir: tmpCrash, diagnosticDir: tmpDiag)
expect(scanned.count == 1 && scanned[0].appName == "RustNote" && scanned[0].source == .panicHook, "scans JSON panic crash report")
if let first = scanned.first, let ghURL = CrashReporter.githubIssueURL(for: first) {
    expect(ghURL.absoluteString.hasPrefix("https://github.com/Kertik-Creative/rustnote/issues/new?"), "builds valid GitHub crash issue URL")
} else {
    expect(false, "failed to build GitHub crash issue URL")
}
try? FileManager.default.removeItem(at: tmpCrash)
try? FileManager.default.removeItem(at: tmpDiag)

print("Summary: \(passed) passed, \(failed) failed")
if failed > 0 { exit(1) }
