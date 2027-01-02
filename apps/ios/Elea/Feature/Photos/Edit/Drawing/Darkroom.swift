import CoreGraphics
import EleaEngine

/// Makes what the graphics chip draws of a photo that is being edited, one picture after the other.
actor Darkroom {
    private let editor: PhotoEditor
    private let developer: Developer
    private var negative: Negative?
    private var photo: DevelopPhoto?
    private var grain: Grained?

    private struct Grained {
        let shape: GrainShape
        let size: PixelSize
        let times: Int
        let texture: FilledTexture
    }

    init(editor: PhotoEditor, developer: Developer) {
        self.editor = editor
        self.developer = developer
    }

    /// The edit as it is now, or how the photo lies `plain`, without light and colour, for a stage of this `size` on which it
    /// is so many times larger than fitting.
    func scene(_ detail: Detailing, plain: Bool, on size: PixelSize, enlarged: Double = 1) throws(DrawingProblem) -> DevelopScene {
        let drawing = plain ? editor.plainDrawing() : editor.drawing(isFine: detail == .fine)
        var photo = try ready(anew: drawing.needsNegative)
        let development = drawing.development
        if let negative {
            if development.evenLight > 0, photo.light == nil { photo.light = try developer.map(negative.light()) }
            if development.needsDetail, photo.areas == nil { try developer.tell(negative.detail(), to: &photo) }
        }
        self.photo = photo
        var scene = DevelopScene(photo: photo, look: try developer.look(development), framing: drawing.framing)
        scene.corners = drawing.corners
        if let shape = drawing.grain {
            let size = scene.place(on: size).size
            scene.grain = try pattern(shape, size, size.timesForGrain(enlarged: enlarged), isFine: detail == .fine)
            scene.grainAmount = drawing.grainAmount
        }
        return scene
    }

    /// Takes the photo from the editor anew with the next picture.
    func forgetPhoto() {
        (negative, photo) = (nil, nil)
    }

    private func ready(anew: Bool) throws(DrawingProblem) -> DevelopPhoto {
        if !anew, let photo { return photo }
        let negative = editor.negative()
        let photo = try developer.photo(negative.picture(), isWide: negative.isWide())
        self.negative = negative
        return photo
    }

    /// For a picture of a size that shows so many times as large. Until that rests, the last one is stretched.
    private func pattern(_ shape: GrainShape, _ size: PixelSize, _ times: Int, isFine: Bool) throws(DrawingProblem) -> FilledTexture? {
        if let grain, grain.shape == shape, grain.size == size, grain.times == times || !isFine { return grain.texture }
        let (width, height) = (size.width * times, size.height * times)
        guard let pattern = editor.grain(shape: shape, width: UInt32(width), height: UInt32(height)) else { return nil }
        let texture = try developer.grain(pattern, width: width, height: height)
        grain = Grained(shape: shape, size: size, times: times, texture: texture)
        return texture
    }
}

nonisolated enum Detailing {
    /// Quick enough for a slider that moves.
    case coarse
    case fine
}

nonisolated struct PixelSize: Hashable, Sendable {
    /// The most pixels of a pattern of grain, 32 MB: finer grain than that has no cells.
    private static let mostGrain = 8_000_000

    var width: Int
    var height: Int

    /// For how many times as many pixels grain is found: by doublings, so that a pattern is stretched by about as much as it is
    /// squeezed.
    func timesForGrain(enlarged: Double) -> Int {
        var times = 1
        while Double(times * 2) <= enlarged * 2.squareRoot(), times * times * 4 * width * height <= Self.mostGrain { times *= 2 }
        return times
    }
}

/// Where a picture lies on its stage, in pixels.
nonisolated struct PixelPlace: Hashable, Sendable {
    var left: Int
    var top: Int
    var size: PixelSize

    var rectangle: CGRect { CGRect(x: left, y: top, width: size.width, height: size.height) }
}

nonisolated extension DevelopScene {
    /// As large as it fits, in the middle.
    func place(on stage: PixelSize) -> PixelPlace {
        let (width, height) = (Double(framing.width), Double(framing.height))
        let scale = min(Double(stage.width) / width, Double(stage.height) / height)
        let size = PixelSize(width: max(Int((width * scale).rounded()), 1), height: max(Int((height * scale).rounded()), 1))
        return PixelPlace(left: (stage.width - size.width) / 2, top: (stage.height - size.height) / 2, size: size)
    }
}

nonisolated private extension Development {
    var needsDetail: Bool { texture != 0 || clarity != 0 || dehaze != 0 }
}
