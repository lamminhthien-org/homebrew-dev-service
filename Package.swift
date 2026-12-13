// swift-tools-version: 5.9
import PackageDescription

let package = Package(
    name: "HomebrewServiceManager",
    platforms: [.macOS(.v13)],
    products: [
        .executable(name: "HomebrewServiceManager", targets: ["HomebrewManager"])
    ],
    targets: [
        .executableTarget(name: "HomebrewManager"),
        .testTarget(name: "HomebrewManagerTests", dependencies: ["HomebrewManager"])
    ]
)
