// swift-tools-version: 5.10
import PackageDescription

let package = Package(
    name: "MacAppManager",
    platforms: [
        .macOS(.v14)
    ],
    products: [
        .library(name: "MacAppManagerCore", targets: ["MacAppManagerCore"]),
        .executable(name: "MacAppManager", targets: ["MacAppManagerApp"]),
        .executable(name: "MacAppManagerSelfTest", targets: ["MacAppManagerSelfTest"]),
    ],
    targets: [
        .target(
            name: "MacAppManagerCore",
            path: "Sources/MacAppManagerCore"
        ),
        .executableTarget(
            name: "MacAppManagerApp",
            dependencies: ["MacAppManagerCore"],
            path: "Sources/MacAppManagerApp"
        ),
        .executableTarget(
            name: "MacAppManagerSelfTest",
            dependencies: ["MacAppManagerCore"],
            path: "Tests/MacAppManagerTests"
        ),
    ]
)
