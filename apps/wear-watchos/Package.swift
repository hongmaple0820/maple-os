// swift-tools-version: 5.9
import PackageDescription

let package = Package(
    name: "MagpieWatchCore",
    platforms: [
        .iOS(.v16),
        .watchOS(.v9),
        .macOS(.v13)
    ],
    products: [
        .library(name: "MagpieWatchCore", targets: ["MagpieWatchCore"])
    ],
    targets: [
        .target(
            name: "MagpieWatchCore",
            path: "Sources/MagpieWatchCore"
        ),
        .testTarget(
            name: "MagpieWatchCoreTests",
            dependencies: ["MagpieWatchCore"],
            path: "Tests/MagpieWatchCoreTests"
        )
    ]
)
