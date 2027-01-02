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
        let texture: FilledTexture
    }

    init(editor: PhotoEditor, developer: Developer) {
        self.editor = editor
        self.developer = developer
    }

    /// The edit as it is now, or how the photo lies `plain`, without light and colour, for a stage of this `size`.
    func scene(_ detail: Detailing, plain: Bool, on size: PixelSize) throws(DrawingProblem) -> DevelopScene {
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
            scene.grain = try pattern(shape, scene.place(on: size).size)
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

    private func pattern(_ shape: GrainShape, _ size: PixelSize) throws(DrawingProblem) -> FilledTexture? {
        if let grain, grain.shape == shape, grain.size == size { return grain.texture }
        guard let pattern = editor.grain(shape: shape, width: UInt32(size.width), height: UInt32(size.height)) else {
            return nil
        }
        let texture = try developer.grain(pattern, width: size.width, height: size.height)
        grain = Grained(shape: shape, size: size, texture: texture)
        return texture
    }
}

nonisolated enum Detailing {
    /// Quick enough for a slider that moves.
    case coarse
    case fine
}

nonisolated struct PixelSize: Hashable, Sendable {
    var width: Int
    var height: Int
}

/// Where a picture lies on its stage, in pixels.
nonisolated struct PixelPlace: Hashable, Sendable {
    var left: Int
    var top: Int
    var size: PixelSize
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
