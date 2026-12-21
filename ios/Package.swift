// swift-tools-version: 6.0

import PackageDescription

// Rust core (kuro-ffi) přeložený pro iOS jako statická knihovna.
// Staví ji scripts/build-rust.sh do rust/<cíl>/libkuro_ffi.a.
let rustTarget = Context.environment["KURO_RUST_TARGET"] ?? "aarch64-apple-ios"
let rustLibDir = "\(Context.packageDirectory)/rust/\(rustTarget)"

let package = Package(
    name: "Kuro",
    platforms: [
        .iOS(.v17),
    ],
    products: [
        // xtool: přesně jeden library produkt = aplikace.
        .library(
            name: "Kuro",
            targets: ["Kuro"]
        ),
    ],
    dependencies: [
        // mpv (+ FFmpeg, libass, MoltenVK …) jako předpřeložené xcframeworky,
        // stejný přehrávač jako Android a desktop.
        .package(url: "https://github.com/mpvkit/MPVKit.git", exact: "1.1.1"),
    ],
    targets: [
        // C rozhraní Rust knihovny (hlavička a modulemap generuje UniFFI).
        .target(
            name: "kuro_ffiFFI",
            path: "Sources/kuro_ffiFFI",
            linkerSettings: [
                .unsafeFlags(["-L", rustLibDir]),
                .linkedLibrary("kuro_ffi"),
                .linkedFramework("Security"),
                .linkedFramework("SystemConfiguration"),
            ]
        ),
        // Swift vrstva nad Rust core (generovaná UniFFI: KuroCore, TitleCard, …).
        .target(
            name: "KuroCore",
            dependencies: ["kuro_ffiFFI"],
            path: "Sources/KuroCore",
            swiftSettings: [.swiftLanguageMode(.v5)]
        ),
        // Aplikace (SwiftUI).
        .target(
            name: "Kuro",
            dependencies: [
                "KuroCore",
                .product(name: "MPVKit", package: "MPVKit"),
            ],
            path: "Sources/Kuro",
            swiftSettings: [.swiftLanguageMode(.v5)]
        ),
    ]
)
