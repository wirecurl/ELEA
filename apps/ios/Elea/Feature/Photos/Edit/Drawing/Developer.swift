import CoreGraphics
import EleaEngine
import Metal
import simd

/// Draws edits on the graphics chip. There is one for the app.
nonisolated final class Developer: Sendable {
    let device: any MTLDevice
    let queue: any MTLCommandQueue
    private let pipeline: any MTLRenderPipelineState

    @MainActor private static var made: Developer?

    /// That of the app, made when somebody edits first.
    @MainActor static var shared: Developer {
        get throws(DrawingProblem) {
            if let made { return made }
            let developer = try Developer()
            made = developer
            return developer
        }
    }

    /// What a target has to hold: the numbers are written as they are, in sRGB.
    static let format = MTLPixelFormat.bgra8Unorm

    init() throws(DrawingProblem) {
        guard let device = MTLCreateSystemDefaultDevice(), let queue = device.makeCommandQueue(),
            let library = try? device.makeDefaultLibrary(bundle: Bundle(for: Developer.self))
        else { throw .noChip }
        let pipeline = MTLRenderPipelineDescriptor()
        pipeline.vertexFunction = library.makeFunction(name: "developVertex")
        pipeline.fragmentFunction = library.makeFunction(name: "developFragment")
        pipeline.colorAttachments[0].pixelFormat = Self.format
        guard let made = try? device.makeRenderPipelineState(descriptor: pipeline) else { throw .noChip }
        self.device = device
        self.queue = queue
        self.pipeline = made
    }

    /// Draws to a place on the target. Beside it stays nothing.
    func draw(
        _ scene: DevelopScene,
        at place: DevelopPlace,
        of target: any MTLTexture,
        with commands: any MTLCommandBuffer
    ) {
        let pass = MTLRenderPassDescriptor()
        pass.colorAttachments[0].texture = target
        pass.colorAttachments[0].loadAction = .clear
        // Black and opaque if not said.
        pass.colorAttachments[0].clearColor = MTLClearColor()
        pass.colorAttachments[0].storeAction = .store
        guard let encoder = commands.makeRenderCommandEncoder(descriptor: pass) else { return }
        defer { encoder.endEncoding() }
        let whole = CGRect(x: 0, y: 0, width: target.width, height: target.height)
        let seen = place.seen.integral.intersection(whole)
        guard !seen.isEmpty else { return }
        encoder.setRenderPipelineState(pipeline)
        encoder.setScissorRect(
            MTLScissorRect(x: Int(seen.minX), y: Int(seen.minY), width: Int(seen.width), height: Int(seen.height))
        )
        var numbers = scene.numbers(at: place)
        encoder.setFragmentBytes(&numbers, length: MemoryLayout<DevelopNumbers>.stride, index: 0)
        for (index, table) in [(1, scene.look.development.table), (2, scene.look.development.relight)] {
            table?.shaper.withUnsafeBytes { shaper in
                if let start = shaper.baseAddress { encoder.setFragmentBytes(start, length: shaper.count, index: index) }
            }
        }
        let layers = scene.look.layers
        var masks = scene.masks
        // There has to be something, also where nobody looks at it.
        if masks.isEmpty { masks.append(DevelopMask()) }
        encoder.setFragmentBytes(&masks, length: MemoryLayout<DevelopMask>.stride * masks.count, index: 3)
        encoder.setFragmentBuffer(scene.look.shapers.buffer, offset: 0, index: 4)
        encoder.setFragmentTextures(
            [
                scene.photo.picture, scene.look.table, scene.photo.light, scene.photo.areas, scene.photo.fine, scene.grain,
                scene.closeUp?.picture, scene.look.relight, scene.photo.codes, scene.photo.brightness, scene.photo.reds,
                scene.photo.yellows,
            ].map { $0?.texture },
            range: 0..<12
        )
        let further = [
            (12, scene.look.edges), (14, layers.map(\.cover)), (22, layers.map(\.table)), (30, layers.map(\.relight)),
        ]
        for (start, textures) in further {
            encoder.setFragmentTextures(textures.map { $0?.texture }, range: start..<(start + textures.count))
        }
        encoder.drawPrimitives(type: .triangle, vertexStart: 0, vertexCount: 3)
    }
}

nonisolated enum DrawingProblem: Error {
    /// There is no graphics chip to draw with, or no memory left on it.
    case noChip
}

/// A texture that nobody writes to any more.
nonisolated struct FilledTexture: @unchecked Sendable {
    let texture: any MTLTexture

    init(_ texture: any MTLTexture) { self.texture = texture }
}

/// The same for a buffer.
nonisolated struct FilledBuffer: @unchecked Sendable {
    let buffer: any MTLBuffer

    init(_ buffer: any MTLBuffer) { self.buffer = buffer }
}

/// A photo without its edit, where the graphics chip finds it.
nonisolated struct DevelopPhoto: Sendable {
    let picture: FilledTexture
    let space: ColourSpace
    /// Only once an edit needs them.
    var light: FilledTexture?
    var areas: FilledTexture?
    var fine: FilledTexture?
    var haze = SIMD4<Float>()
    /// The light on the sensor behind the photo, in codes.
    var codes: FilledTexture?
    /// For the ranges of masks.
    var brightness: FilledTexture?
    var reds: FilledTexture?
    var yellows: FilledTexture?
}

/// A part of a photo in more pixels than its picture has.
nonisolated struct DevelopCloseUp: Sendable {
    let picture: FilledTexture
    /// Where that lies, 0 to 1 across and down the photo.
    let place: CGRect
    /// What it was made for.
    let cut: CGRect
}

/// Light and colour, where the graphics chip finds them.
nonisolated struct DevelopLook: Sendable {
    let table: FilledTexture
    /// What changes the light behind the photo.
    let relight: FilledTexture?
    let development: Development
    /// The masks of that, one by one.
    let layers: [DevelopLayer]
    /// Of the subjects of those.
    let edges: [FilledTexture?]
    /// The shapers of their tables, and then those of what changes the light behind them.
    let shapers: FilledBuffer
}

/// A mask.
nonisolated struct DevelopLayer: Sendable {
    let cover: FilledTexture?
    /// Which of the subjects it is of.
    let subject: Int?
    let table: FilledTexture?
    let relight: FilledTexture?
}

/// All there is to draw of an edit.
nonisolated struct DevelopScene: Sendable {
    var photo: DevelopPhoto
    var closeUp: DevelopCloseUp?
    var look: DevelopLook
    var framing: Framing
    var corners: Corners?
    var grain: FilledTexture?
    /// 0 to 1.
    var grainAmount: Float = 0

    func numbers(at place: DevelopPlace) -> DevelopNumbers {
        var numbers = DevelopNumbers()
        numbers.framing = place.toPhoto.inFloats
        numbers.placing = place.toShown.inFloats
        numbers.isOpen = place.isOpen
        numbers.toSrgb = photo.space.toSrgb
        numbers.isWide = photo.space == .displayP3
        numbers.luminance = photo.space.luminance
        numbers.haze = photo.haze
        let development = look.development
        numbers.amounts = SIMD4(development.texture, development.clarity, development.dehaze, development.exposure)
        numbers.evenLight = photo.light == nil ? 0 : development.evenLight
        if photo.areas == nil { numbers.amounts.x = 0; numbers.amounts.y = 0; numbers.amounts.z = 0 }
        if let corners {
            numbers.corners = SIMD4(corners.across, corners.down, corners.power, corners.depth)
            numbers.edge = SIMD2(corners.from, corners.to)
        }
        if let grain {
            numbers.grain = grainAmount
            numbers.grainSize = SIMD2(Float(grain.texture.width), Float(grain.texture.height))
        }
        if let closeUp {
            numbers.closeUpOrigin = SIMD2(Float(closeUp.place.minX), Float(closeUp.place.minY))
            numbers.closeUpTimes = SIMD2(Float(1 / closeUp.place.width), Float(1 / closeUp.place.height))
        }
        numbers.samples = development.table.size
        numbers.relightSamples = photo.codes == nil ? 0 : development.relight?.size ?? 0
        numbers.shapes = UInt32(development.table.shaper.count / MemoryLayout<Float>.stride - 1)
        numbers.isLit = development.isLit
        numbers.hasCodes = photo.codes != nil
        numbers.masks = UInt32(development.masks.count)
        numbers.subjects = UInt32(look.edges.count)
        numbers.hasBrightness = photo.brightness != nil
        numbers.hasTints = photo.reds != nil
        return numbers
    }

    var masks: [DevelopMask] {
        zip(look.development.masks, look.layers).map { layer, drawn in
            var mask = DevelopMask()
            mask.more = SIMD4(layer.more)
            if let brightness = layer.brightness {
                (mask.low, mask.high) = (brightness.low, brightness.high)
                mask.isRangeInverted = brightness.isInverted ? 1 : 0
            }
            if let tints = layer.tints {
                (mask.along, mask.beside) = (SIMD3(tints.rows[0..<3]), SIMD3(tints.rows[3..<6]))
                mask.isTintInverted = tints.isInverted ? 1 : 0
            }
            mask.relightSamples = photo.codes == nil ? 0 : layer.relight?.size ?? 0
            mask.subject = drawn.subject.map { UInt32($0 + 1) } ?? 0
            return mask
        }
    }
}

nonisolated extension Developer {
    func photo(_ picture: Picture, isWide: Bool) throws(DrawingProblem) -> DevelopPhoto {
        DevelopPhoto(picture: try self.picture(picture), space: isWide ? .displayP3 : .srgb)
    }

    /// With smaller copies of it, for when it is shown smaller than it is.
    func picture(_ picture: Picture) throws(DrawingProblem) -> FilledTexture {
        let texture = try texture(.rgba8Unorm, Int(picture.width), Int(picture.height), isMipmapped: true)
        texture.fill(with: picture.pixels, rowBytes: Int(picture.width) * 4)
        try makeSmallerCopies(of: texture)
        return FilledTexture(texture)
    }

    /// Of bands of rows, each made when it is its turn. Nil if one is not to be had, or nobody waits any more.
    func picture(_ size: PixelSize, band: Int, _ pixels: (Range<Int>) -> Data?) throws(DrawingProblem) -> FilledTexture? {
        let texture = try texture(.rgba8Unorm, size.width, size.height, isMipmapped: true)
        for top in stride(from: 0, to: size.height, by: band) {
            let rows = top..<min(top + band, size.height)
            guard !Task.isCancelled, let some = pixels(rows) else { return nil }
            texture.fill(rows, with: some, rowBytes: size.width * 4)
        }
        try makeSmallerCopies(of: texture)
        return FilledTexture(texture)
    }

    private func makeSmallerCopies(of texture: any MTLTexture) throws(DrawingProblem) {
        guard texture.mipmapLevelCount > 1 else { return }
        guard let commands = queue.makeCommandBuffer(), let blit = commands.makeBlitCommandEncoder() else { throw .noChip }
        blit.generateMipmaps(for: texture)
        blit.endEncoding()
        commands.commit()
    }

    func map(_ texels: Texels) throws(DrawingProblem) -> FilledTexture {
        let texture = try texture(.rgba16Float, Int(texels.width), Int(texels.height))
        texture.fill(with: texels.halves, rowBytes: Int(texels.width) * 8)
        return FilledTexture(texture)
    }

    func tell(_ detail: Detail, to photo: inout DevelopPhoto) throws(DrawingProblem) {
        let fine = try texture(.rg8Unorm, Int(detail.fineWidth), Int(detail.fineHeight))
        fine.fill(with: detail.fine, rowBytes: Int(detail.fineWidth) * 2)
        photo.areas = try map(detail.areas)
        photo.fine = FilledTexture(fine)
        photo.haze = SIMD4(detail.haze[0], detail.haze[1], detail.haze[2], detail.haze[3])
    }

    /// Of a picture of this size, which is the one to be shown.
    func grain(_ pattern: Data, width: Int, height: Int) throws(DrawingProblem) -> FilledTexture {
        let texture = try texture(.rgba8Unorm, width, height)
        texture.fill(with: pattern, rowBytes: width * 4)
        return FilledTexture(texture)
    }

    /// How much of a mask is where.
    func cover(_ cells: Cells) throws(DrawingProblem) -> FilledTexture {
        let texture = try texture(.rg8Unorm, Int(cells.width), Int(cells.height))
        texture.fill(with: cells.bytes, rowBytes: Int(cells.width) * 2)
        return FilledTexture(texture)
    }

    /// With what says where its masks are, one by one, and the edges of the subjects that these are of.
    func look(
        _ development: Development,
        places: [(cover: FilledTexture, subject: Int?)],
        edges: [FilledTexture]
    ) throws(DrawingProblem) -> DevelopLook {
        var layers: [DevelopLayer] = []
        for (mask, (cover, subject)) in zip(development.masks, places) {
            let (table, relight) = (try samples(of: mask.table), try mask.relight.map(samples))
            layers.append(DevelopLayer(cover: cover, subject: subject, table: table, relight: relight))
        }
        let length = development.table.shaper.count
        let none = Data(count: length)
        let shapers = (development.masks.map(\.table.shaper) + development.masks.map { $0.relight?.shaper ?? none }).reduce(Data(), +)
        return DevelopLook(
            table: try samples(of: development.table),
            relight: try development.relight.map(samples),
            development: development,
            layers: layers,
            edges: edges,
            shapers: try buffer(shapers.isEmpty ? none : shapers)
        )
    }

    private func buffer(_ bytes: Data) throws(DrawingProblem) -> FilledBuffer {
        let made = bytes.withUnsafeBytes { bytes in
            bytes.baseAddress.flatMap { device.makeBuffer(bytes: $0, length: bytes.count, options: .storageModeShared) }
        }
        guard let made else { throw .noChip }
        return FilledBuffer(made)
    }

    private func samples(of table: Table) throws(DrawingProblem) -> FilledTexture {
        let side = Int(table.size)
        let descriptor = MTLTextureDescriptor()
        descriptor.textureType = .type3D
        descriptor.pixelFormat = .rgba32Float
        (descriptor.width, descriptor.height, descriptor.depth) = (side, side, side)
        guard let texture = device.makeTexture(descriptor: descriptor) else { throw .noChip }
        texture.fill(with: table.samples, rowBytes: side * 16)
        return FilledTexture(texture)
    }

    private func texture(
        _ format: MTLPixelFormat,
        _ width: Int,
        _ height: Int,
        isMipmapped: Bool = false
    ) throws(DrawingProblem) -> any MTLTexture {
        let descriptor = MTLTextureDescriptor.texture2DDescriptor(
            pixelFormat: format,
            width: width,
            height: height,
            mipmapped: isMipmapped
        )
        guard let texture = device.makeTexture(descriptor: descriptor) else { throw .noChip }
        return texture
    }
}

nonisolated extension MTLTexture {
    fileprivate func fill(with bytes: Data, rowBytes: Int) { fill(0..<height, with: bytes, rowBytes: rowBytes) }

    fileprivate func fill(_ rows: Range<Int>, with bytes: Data, rowBytes: Int) {
        let region = MTLRegion(
            origin: MTLOrigin(x: 0, y: rows.lowerBound, z: 0),
            size: MTLSize(width: width, height: rows.count, depth: depth)
        )
        bytes.withUnsafeBytes { bytes in
            guard let start = bytes.baseAddress, bytes.count == rowBytes * rows.count * depth else { return }
            replace(
                region: region,
                mipmapLevel: 0,
                slice: 0,
                withBytes: start,
                bytesPerRow: rowBytes,
                bytesPerImage: rowBytes * rows.count
            )
        }
    }
}
