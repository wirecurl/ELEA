import CoreGraphics
import EleaEngine
import Foundation
import Metal
import Testing

@testable import Elea

/// An edit to compare, and the pictures for that.
nonisolated struct SampleSettings: CustomTestStringConvertible, Sendable {
    let name: String
    let adjustments: String
    var geometry = #""mirrored":false,"quarterTurns":0,"straighten":0,"crop":{"left":0,"top":0,"width":1,"height":1}"#
    /// Whether it depends on what is where.
    var needsPlaces = false
    /// Whether it starts from the light behind the photo.
    var isLit = false
    /// As JSON, one after the other.
    var masks: [String] = []
    /// The same.
    var spots: [String] = []
    var eyes: [String] = []
    var table: String?

    var testDescription: String { name }

    var edit: SampleEdit {
        let lists = [("masks", masks), ("retouch", spots), ("eyes", eyes)].filter { !$0.1.isEmpty }
        let more = (isLit ? #""raw":1,"# : "") + lists.map { #""\#($0)":[\#($1.joined(separator: ","))],"# }.joined()
        return SampleEdit(settings: "{\(geometry),\(more)\"adjustments\":{\(adjustments)}}", table: table)
    }

    static let looks = [
        "clear", "portrait", "golden", "soft", "faded", "deep", "dusk", "nordic", "meadow", "slate", "ember", "silver",
        "charcoal", "mist", "umber",
    ].map { Self(name: $0, adjustments: "\"look\":{\"name\":\"\($0)\",\"strength\":100}") }

    static let all =
        looks + [
            Self(name: "nothing", adjustments: ""),
            Self(name: "light", adjustments: #""exposure":1.4,"contrast":30,"highlights":-60,"shadows":70,"whites":20,"blacks":-30"#),
            Self(
                name: "imported",
                adjustments: #""look":{"name":"Swap","lut":"\#(String(repeating: "a", count: 64))","strength":80}"#,
                table: .swapped
            ),
            Self(name: "even light", adjustments: #""evenLight":80,"exposure":0.5"#, needsPlaces: true),
            Self(name: "texture", adjustments: #""texture":70"#, needsPlaces: true),
            Self(name: "smoothed", adjustments: #""texture":-70"#, needsPlaces: true),
            Self(name: "clarity", adjustments: #""clarity":80"#, needsPlaces: true),
            Self(name: "dehaze", adjustments: #""dehaze":70"#, needsPlaces: true),
            Self(name: "haze", adjustments: #""dehaze":-70"#, needsPlaces: true),
            Self(name: "dark corners", adjustments: #""vignette":{"amount":-80,"midpoint":30,"feather":60,"roundness":-40}"#),
            Self(name: "bright corners", adjustments: #""vignette":{"amount":60,"midpoint":50,"feather":20,"roundness":70}"#),
            Self(name: "grain", adjustments: #""grain":{"amount":80,"size":40,"roughness":60}"#),
            Self(
                name: "cropped",
                adjustments: #""contrast":20"#,
                geometry: #""mirrored":true,"quarterTurns":1,"straighten":0,"crop":{"left":0.1,"top":0.2,"width":0.5,"height":0.6}"#
            ),
        ]

    static let lit = [
        Self(name: "nothing", adjustments: "", isLit: true),
        Self(name: "warm", adjustments: #""temperature":60"#, isLit: true),
        Self(name: "cold", adjustments: #""temperature":-100,"tint":20,"contrast":15"#, isLit: true),
        Self(name: "dark", adjustments: #""exposure":-2,"process":2"#, isLit: true),
        Self(name: "bright", adjustments: #""exposure":0.7,"process":2,"temperature":-40,"saturation":20"#, isLit: true),
        Self(
            name: "all at once",
            adjustments: #""exposure":-1,"process":2,"temperature":20,"evenLight":40,"clarity":30,"dehaze":25"#,
            needsPlaces: true,
            isLit: true
        ),
    ]

    private static let circle = #""circle":{"centre":[0.35,0.4],"radii":[0.3,0.2],"angle":20,"feather":60}"#
    private static let gradient = #""gradient":{"from":[0.2,0.1],"to":[0.7,0.6]}"#
    private static let stroke = #""strokes":[{"radius":0.08,"softness":40,"points":[[0.2,0.6],[0.5,0.3],[0.9,0.5]]}]"#

    private static let subject = #""subject":{"map":"\#(String(repeating: "a", count: 64))"}"#
    private static let sky = #""subject":{"map":"\#(String(repeating: "b", count: 64))","kind":"sky"}"#

    static let masked = [
        Self(name: "circle", adjustments: #""contrast":20"#, masks: [#"{\#(circle),"adjustments":{"exposure":-1.5,"saturation":-40}}"#]),
        Self(
            name: "painted and inverted",
            adjustments: "",
            masks: [#"{\#(stroke),"inverted":true,"adjustments":{"exposure":1,"temperature":30}}"#]
        ),
        Self(
            name: "shapes",
            adjustments: #""exposure":0.3"#,
            masks: [#"{\#(gradient),"parts":[{\#(circle),"subtracts":true},{\#(stroke)}],"adjustments":{"shadows":60,"tint":-30}}"#]
        ),
        Self(
            name: "brightness",
            adjustments: "",
            masks: [
                #"{\#(gradient),"brightness":{"low":40,"high":70},"adjustments":{"exposure":-2}}"#,
                #"{\#(circle),"brightness":{"low":20,"high":60,"inverted":true},"adjustments":{"exposure":1}}"#,
            ]
        ),
        Self(
            name: "colours",
            adjustments: #""vibrance":30"#,
            masks: [
                #"{\#(gradient),"color":{"red":-4,"yellow":-8,"tolerance":40},"adjustments":{"saturation":-100}}"#,
                #"{\#(circle),"color":{"red":8,"yellow":6,"tolerance":60,"inverted":true},"adjustments":{"exposure":-1}}"#,
            ]
        ),
        Self(
            name: "detail",
            adjustments: #""clarity":30,"evenLight":40,"exposure":0.5"#,
            masks: [
                #"{\#(circle),"adjustments":{"clarity":60,"texture":50,"exposure":-1}}"#,
                #"{\#(gradient),"adjustments":{"dehaze":60,"texture":-80}}"#,
            ]
        ),
        Self(name: "subject", adjustments: #""contrast":20"#, masks: [#"{\#(subject),"adjustments":{"exposure":-2}}"#]),
        Self(
            name: "sky and subject",
            adjustments: "",
            masks: [
                #"{\#(sky),"inverted":true,"parts":[{\#(circle),"subtracts":true}],"brightness":{"low":30,"high":90},"adjustments":{"exposure":1}}"#,
                #"{\#(subject),"parts":[{\#(stroke)}],"adjustments":{"temperature":50,"saturation":-60}}"#,
                #"{\#(subject),"inverted":true,"adjustments":{"shadows":40}}"#,
            ]
        ),
        Self(
            name: "as many as there may be",
            adjustments: #""look":{"name":"golden","strength":80}"#,
            masks: (0..<8).map {
                #"{"circle":{"centre":[\#(0.1 * Double($0) + 0.1),0.4],"radii":[0.15,0.3],"angle":0,"feather":80},"adjustments":{"exposure":\#($0 % 2 == 0 ? 1 : -1)}}"#
            }
        ),
    ]

    /// As the editor of the app puts it together.
    func scene(of negative: Negative, by developer: Developer, _ detail: Detailing = .fine) async throws -> DevelopScene {
        let picture = negative.picture()
        let framing = edit.framing(width: picture.width, height: picture.height)
        // Each pixel as it is.
        let stage = PixelSize(width: Int(framing.width), height: Int(framing.height))
        return try await Darkroom(editor: FakeEditor(edit, on: negative), developer: developer)
            .scene(detail, plain: false, on: stage)
    }
}

nonisolated extension String {
    /// A table in the format of Adobe that gives each channel the numbers of the next.
    static let swapped =
        "LUT_3D_SIZE 2\n"
        + (0..<8).map { "\(($0 >> 1) & 1) \(($0 >> 2) & 1) \($0 & 1)\n" }.joined()
}

nonisolated extension Developer {
    /// What a scene shows, pixel by pixel.
    func picture(of scene: DevelopScene) throws -> Picture {
        let (width, height) = (Int(scene.framing.width), Int(scene.framing.height))
        return try picture(of: scene, at: scene.filling(CGRect(x: 0, y: 0, width: width, height: height)), width, height)
    }

    /// What of it is on a target of this size when it lies at a place.
    func picture(of scene: DevelopScene, at place: DevelopPlace, _ width: Int, _ height: Int) throws -> Picture {
        let descriptor = MTLTextureDescriptor.texture2DDescriptor(
            pixelFormat: Self.format,
            width: width,
            height: height,
            mipmapped: false
        )
        descriptor.usage = .renderTarget
        guard let target = device.makeTexture(descriptor: descriptor), let commands = queue.makeCommandBuffer() else {
            throw DrawingProblem.noChip
        }
        draw(scene, at: place, of: target, with: commands)
        commands.commit()
        commands.waitUntilCompleted()
        var pixels = Data(count: width * height * 4)
        pixels.withUnsafeMutableBytes { bytes in
            guard let start = bytes.baseAddress else { return }
            target.getBytes(
                start,
                bytesPerRow: width * 4,
                from: MTLRegionMake2D(0, 0, width, height),
                mipmapLevel: 0
            )
            for pixel in stride(from: 0, to: bytes.count, by: 4) { bytes.swapAt(pixel, pixel + 2) }
        }
        return Picture(
            width: UInt32(width),
            height: UInt32(height),
            pixels: pixels,
            version: 0,
            standsIn: false
        )
    }
}

nonisolated extension Picture {
    /// Every 255th of a cube of colours in rows that have little to do with each other.
    static let colours = Picture(width: 512, height: 512) { x, y in
        let index = (y * 512 + x) &* 2_654_435_761 >> 6
        return SIMD3(UInt8(truncatingIfNeeded: index), UInt8(truncatingIfNeeded: index >> 8), UInt8(truncatingIfNeeded: index >> 16))
    }

    /// Dark and bright areas with soft and hard edges, and something fine in them.
    static let scene = Picture(width: 720, height: 540) { x, y in
        let (across, down) = (Double(x) / 720, Double(y) / 540)
        let sky = down < 0.4 + 0.06 * sin(across * 9)
        let fine = 14 * sin(Double(x) * 0.9) * cos(Double(y) * 0.7) + Double((x &* 7919 ^ y &* 104_729) % 13)
        let base = sky ? SIMD3(150 + 80 * across, 175 + 60 * across, 215.0) : SIMD3(28 + 60 * across, 36 + 40 * across, 22.0)
        let face = hypot(across - 0.3, (down - 0.65) * 0.75) < 0.14 ? SIMD3(190.0, 140, 115) : base
        let color = face + fine
        return SIMD3(UInt8(color.x.clamped), UInt8(color.y.clamped), UInt8(color.z.clamped))
    }

    private init(width: Int, height: Int, color: (Int, Int) -> SIMD3<UInt8>) {
        var pixels = Data(capacity: width * height * 4)
        for y in 0..<height {
            for x in 0..<width {
                let color = color(x, y)
                pixels.append(contentsOf: [color.x, color.y, color.z, 255])
            }
        }
        self.init(width: UInt32(width), height: UInt32(height), pixels: pixels, version: 0, standsIn: false)
    }
}

nonisolated extension Double {
    fileprivate var clamped: Double { min(max(self, 0), 255) }
}

/// How far two pictures are apart, in steps of 255.
nonisolated struct Gap: CustomStringConvertible {
    let mean: Double
    let most: Int
    /// The part of all numbers that are more than one step apart.
    let beyond: Double

    init(between one: Picture, and other: Picture) throws {
        guard one.width == other.width, one.height == other.height else { throw DrawingProblem.noChip }
        var (sum, most, beyond) = (0, 0, 0)
        for (place, (a, b)) in zip(one.pixels, other.pixels).enumerated() where place % 4 < 3 {
            let gap = abs(Int(a) - Int(b))
            sum += gap
            most = max(most, gap)
            if gap > 1 { beyond += 1 }
        }
        let count = Double(one.width * one.height * 3)
        (mean, self.most, self.beyond) = (Double(sum) / count, most, Double(beyond) / count)
    }

    var description: String {
        "mean \(mean.formatted(.number.precision(.fractionLength(3)))), most \(most), beyond one step \((beyond * 100).formatted(.number.precision(.fractionLength(3)))) %"
    }
}

nonisolated extension Negative {
    /// Knows the subject and the sky of the samples: a disc beside the middle, and what is above a slope.
    func taught() -> Negative {
        let (width, height) = (48, 36)
        func cells(_ isIn: (Int, Int) -> Bool) -> Data {
            Data((0..<height).flatMap { row in (0..<width).map { isIn($0, row) ? 255 : 0 } })
        }
        learn(
            map: String(repeating: "a", count: 64),
            width: UInt32(width),
            cells: cells { column, row in
                (column - 20) * (column - 20) + (row - 18) * (row - 18) < 130
            }
        )
        learn(map: String(repeating: "b", count: 64), width: UInt32(width), cells: cells { column, row in row * 3 < 30 + column })
        return self
    }
}
