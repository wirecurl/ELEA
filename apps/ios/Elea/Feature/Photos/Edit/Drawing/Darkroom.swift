import CoreGraphics
import EleaEngine

/// Makes what the graphics chip draws of a photo that is being edited, one picture after the other.
actor Darkroom {
    private let editor: PhotoEditor
    private let developer: Developer
    private var negative: Negative?
    /// The light that the codes of the photo are of.
    private var sensor: UInt32?
    private var photo: DevelopPhoto?
    /// Of the masks there were last.
    private var covers: [(cover: Cover, texture: FilledTexture)] = []
    private var subjects: [(subject: Found, edges: FilledTexture)] = []
    private var grain: Grained?
    private var pixels: CloseUpPixels?
    private var closeUp: Refined?

    /// Rows of a close-up that are refined before it is asked whether anybody still waits for it.
    private static let band = 512

    private struct Grained {
        let shape: GrainShape
        let size: PixelSize
        let times: Int
        let texture: FilledTexture
    }

    private struct Refined {
        let refinement: Refinement?
        let part: PixelArea
        let drawn: DevelopCloseUp
    }

    init(editor: PhotoEditor, developer: Developer) {
        self.editor = editor
        self.developer = developer
    }

    /// The edit as it is now, or how the photo lies `plain`, without light and colour, for a stage of this `size` on which it
    /// is so many times larger than fitting. While that shows more than the picture has, it has `sight` of a part.
    func scene(
        _ detail: Detailing,
        plain: Bool,
        on size: PixelSize,
        enlarged: Double = 1,
        sight: Sight? = nil
    ) throws(DrawingProblem) -> DevelopScene {
        let drawing = plain ? editor.plainDrawing() : editor.drawing(isFine: detail == .fine)
        // Nobody sees the picture below a close-up, and both take too long for a slider that moves.
        let isCovered = detail == .coarse && sight.map(covers) ?? false
        let development = drawing.development
        let isOtherLight = development.isRelit && negative?.sensor() != drawing.sensor
        var photo = try ready(anew: isOtherLight || drawing.needsRetouch || drawing.needsNegative && !isCovered)
        if let negative {
            if development.evenLight > 0, photo.light == nil { photo.light = try developer.map(negative.light()) }
            if development.needsDetail, photo.areas == nil { try developer.tell(negative.detail(), to: &photo) }
            if development.masks.contains(where: { $0.brightness != nil }), photo.brightness == nil {
                photo.brightness = try developer.map(negative.brightness())
            }
            if development.masks.contains(where: { $0.tints != nil }), photo.reds == nil {
                let tints = negative.tints()
                (photo.reds, photo.yellows) = (try developer.map(tints[0]), try developer.map(tints[1]))
            }
            if development.isRelit, sensor != negative.sensor() {
                photo.codes = if let codes = negative.codes() { try developer.picture(codes) } else { nil }
                sensor = negative.sensor()
            }
        }
        self.photo = photo
        var scene = DevelopScene(photo: photo, look: try look(development), framing: drawing.framing)
        scene.corners = drawing.corners
        scene.closeUp = try closeUp(of: sight, in: photo.space, drawing.refinement, isWhole: detail == .fine)
        if let shape = drawing.grain {
            let size = scene.place(on: size).size
            scene.grain = try pattern(shape, size, size.timesForGrain(enlarged: enlarged), isFine: detail == .fine)
            scene.grainAmount = drawing.grainAmount
        }
        return scene
    }

    private func look(_ development: Development) throws(DrawingProblem) -> DevelopLook {
        // Those of an edit that is compared with the photo come back.
        guard !development.masks.isEmpty else { return try developer.look(development, places: [], edges: []) }
        var now: [(cover: Cover, texture: FilledTexture)] = []
        var found: [(subject: Found, edges: FilledTexture)] = []
        for mask in development.masks {
            if let known = covers.first(where: { $0.cover.isSame(other: mask.cover) }) {
                now.append(known)
            } else {
                now.append((mask.cover, try developer.cover(mask.cover.cells())))
            }
            guard let subject = mask.subject, !found.contains(where: { $0.subject.isSame(other: subject) }) else { continue }
            if let known = subjects.first(where: { $0.subject.isSame(other: subject) }) {
                found.append(known)
            } else {
                found.append((subject, try developer.map(subject.edges())))
            }
        }
        (covers, subjects) = (now, found)
        let places = zip(development.masks, now).map { mask, cover in
            let subject = mask.subject.flatMap { subject in found.firstIndex { $0.subject.isSame(other: subject) } }
            return (cover: cover.texture, subject: subject)
        }
        return try developer.look(development, places: places, edges: found.map(\.edges))
    }

    /// Takes the photo from the editor anew with the next picture.
    func forgetPhoto() {
        (negative, photo, sensor) = (nil, nil, nil)
    }

    /// Nil gives back the memory of the last one.
    func take(_ pixels: CloseUpPixels?) { (self.pixels, closeUp) = (pixels, nil) }

    private func covers(_ sight: Sight) -> Bool {
        pixels.map { $0.space == photo?.space && $0.cut.area.contains(sight.area) } ?? false
    }

    /// What there is of the photo in more pixels, refined where it is in sight or as a `whole`.
    private func closeUp(
        of sight: Sight?,
        in space: ColourSpace,
        _ refinement: Refinement?,
        isWhole: Bool
    ) throws(DrawingProblem) -> DevelopCloseUp? {
        guard let pixels, pixels.space == space else { return nil }
        // To copy them is quick.
        let isWhole = isWhole || refinement == nil
        let wanted = sight.flatMap { isWhole ? pixels.part : pixels.part(in: $0.area) }
        if let closeUp, closeUp.refinement == refinement, wanted.map(closeUp.part.contains) ?? true { return closeUp.drawn }
        guard let sight, let wanted else { return nil }
        let picture = try developer.picture(PixelSize(width: wanted.width, height: wanted.height), band: Self.band) { rows in
            let (top, bottom) = (wanted.top + UInt32(rows.lowerBound), wanted.top + UInt32(rows.upperBound))
            return pixels.refined(refinement, PixelArea(left: wanted.left, top: top, right: wanted.right, bottom: bottom))
        }
        guard let picture else { return nil }
        let drawn = DevelopCloseUp(picture: picture, place: pixels.place(of: wanted), cut: isWhole ? pixels.cut.area : sight.area)
        closeUp = Refined(refinement: refinement, part: wanted, drawn: drawn)
        return drawn
    }

    private func ready(anew: Bool) throws(DrawingProblem) -> DevelopPhoto {
        if !anew, let photo { return photo }
        let negative = editor.negative()
        var photo = try developer.photo(negative.picture(), isWide: negative.isWide())
        // The same light is behind it, unless the negative says so.
        photo.codes = self.photo?.codes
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
    /// Whether it changes the light behind the photo anywhere.
    var isRelit: Bool { relight != nil || masks.contains { $0.relight != nil } }

    var needsDetail: Bool {
        texture != 0 || clarity != 0 || dehaze != 0 || masks.contains { $0.more[0..<3].contains { $0 != 0 } }
    }
}
