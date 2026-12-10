// swift-tools-version:5.9
// RTI v2 menubar app: recall panel, research view and background sync over
// the `rti` engine (../engine). No dependencies.
import PackageDescription

let package = Package(
    name: "RTIv2",
    platforms: [.macOS(.v14)],
    targets: [
        .executableTarget(
            name: "RTIv2",
            path: "Sources/RTIv2"
        ),
    ],
    swiftLanguageVersions: [.v5]
)
