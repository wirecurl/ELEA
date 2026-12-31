// swift-tools-version: 6.2
import PackageDescription

// What Rust computes. `scripts/engine.sh` writes the framework and the sources in Generated.
let package = Package(
    name: "Engine",
    platforms: [.iOS(.v26)],
    products: [.library(name: "EleaEngine", targets: ["EleaEngine"])],
    targets: [
        .binaryTarget(name: "EleaEngineFFI", path: "EleaEngineFFI.xcframework"),
        .target(name: "EleaEngine", dependencies: ["EleaEngineFFI"]),
    ]
)
