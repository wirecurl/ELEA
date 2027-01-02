import simd

/// As `Numbers` in Develop.metal, field by field.
nonisolated struct DevelopNumbers {
    var framing = matrix_identity_float3x3
    var placing = matrix_identity_float3x3
    var toSrgb = matrix_identity_float3x3
    var luminance = SIMD3<Float>()
    var shownLuminance = ColourSpace.srgb.luminance
    var haze = SIMD4<Float>()
    var amounts = SIMD4<Float>()
    var corners = SIMD4<Float>()
    var edge = SIMD2<Float>()
    var grainSize = SIMD2<Float>()
    var closeUpOrigin = SIMD2<Float>()
    var closeUpTimes = SIMD2<Float>()
    var evenLight: Float = 0
    var grain: Float = 0
    var samples: UInt32 = 0
    var relightSamples: UInt32 = 0
    var shapes: UInt32 = 0
    var masks: UInt32 = 0
    var subjects: UInt32 = 0
    var isWide = false
    var isLit = false
    var isOpen = false
    var hasCodes = false
    var hasBrightness = false
    var hasTints = false
}

/// As `Mask` in Develop.metal, field by field.
nonisolated struct DevelopMask {
    var more = SIMD4<Float>()
    var along = SIMD3<Float>()
    var beside = SIMD3<Float>()
    var low: Float = 0
    var high: Float = 1
    var isRangeInverted: Float = 0
    var isTintInverted: Float = 0
    var relightSamples: UInt32 = 0
    var subject: UInt32 = 0
}

/// What the numbers of a photo mean.
nonisolated enum ColourSpace {
    case srgb
    case displayP3

    /// The light each channel adds.
    var luminance: SIMD3<Float> {
        switch self {
        case .srgb: SIMD3(0.212_639, 0.715_168_68, 0.072_192_32)
        case .displayP3: SIMD3(0.228_974_56, 0.691_738_52, 0.079_286_91)
        }
    }

    var toSrgb: simd_float3x3 {
        switch self {
        case .srgb: matrix_identity_float3x3
        case .displayP3:
            simd_float3x3(rows: [
                SIMD3(1.224_940_2, -0.224_940_18, 0), SIMD3(-0.042_056_955, 1.042_057, 0),
                SIMD3(-0.019_637_555, -0.078_636_05, 1.098_273_6),
            ])
        }
    }
}
