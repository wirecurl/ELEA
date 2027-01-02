import CoreGraphics
import EleaEngine
import simd

/// Where a scene lies on its target, in pixels of that.
nonisolated struct DevelopPlace {
    /// Outside of it nothing is drawn.
    let seen: CGRect
    /// From a pixel to the place in the photo, 0 to 1 across and down.
    let toPhoto: simd_double3x3
    /// And to the one in what the edit leaves of it.
    let toShown: simd_double3x3
    /// Whether the photo shows beside that as well.
    let isOpen: Bool
}

nonisolated extension DevelopScene {
    /// What the edit leaves of the photo, filling a rectangle.
    func filling(_ rectangle: CGRect) -> DevelopPlace {
        let toShown = simd_double3x3(from: rectangle)
        return DevelopPlace(
            seen: rectangle,
            toPhoto: simd_double3x3(rows: framing.rows) * toShown,
            toShown: toShown,
            isOpen: false
        )
    }
}

nonisolated extension simd_double3x3 {
    /// Of nine numbers, row by row.
    init(rows numbers: [Float]) {
        let row = { SIMD3(Double(numbers[$0]), Double(numbers[$0 + 1]), Double(numbers[$0 + 2])) }
        self.init(rows: [row(0), row(3), row(6)])
    }

    /// From a point to its place in a rectangle, 0 to 1 across and down.
    init(from rectangle: CGRect) {
        self.init(rows: [
            SIMD3(1 / rectangle.width, 0, -rectangle.minX / rectangle.width),
            SIMD3(0, 1 / rectangle.height, -rectangle.minY / rectangle.height),
            SIMD3(0, 0, 1),
        ])
    }

    var inFloats: simd_float3x3 { simd_float3x3(SIMD3(columns.0), SIMD3(columns.1), SIMD3(columns.2)) }
}
