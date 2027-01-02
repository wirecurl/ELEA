import CoreGraphics
import EleaEngine
import Observation

/// The picture of an edit, which follows every change of it. What changes again before its picture is made gets none.
@Observable
final class EditPreview {
    private(set) var scene: DevelopScene?
    private(set) var problem: DrawingProblem?

    /// Shows the photo without the light and colour of the edit, to compare.
    var isPlain = false {
        didSet { if isPlain != oldValue { changed() } }
    }

    /// Of the view that shows it, in pixels.
    @ObservationIgnored var stage = PixelSize(width: 0, height: 0) {
        didSet { if stage != oldValue { changed() } }
    }

    /// How many times larger than fitting it shows. Grain is found for that once fingers rest.
    @ObservationIgnored var enlargement = 1.0 {
        didSet { if enlargement != oldValue, scene?.grain != nil, following == nil { rest() } }
    }

    /// What shows of it in more pixels than it has.
    @ObservationIgnored private var sight: Sight?
    @ObservationIgnored private var closeUp: CloseUp?
    /// Whether the photo has more.
    @ObservationIgnored private var hasMore: Bool?

    @ObservationIgnored let developer: Developer
    @ObservationIgnored private let editor: PhotoEditor
    @ObservationIgnored private let darkroom: Darkroom
    @ObservationIgnored private var isStale = false
    @ObservationIgnored private var following: Task<Void, Never>?
    @ObservationIgnored private var resting: Task<Void, Never>?
    @ObservationIgnored private var isClosed = false

    /// How long nothing changes before a fine picture is made: it would hold up the next one of a slider.
    private static let pause = Duration.milliseconds(120)
    private static let patience = 20

    init(of editor: PhotoEditor, by developer: Developer) {
        self.editor = editor
        self.developer = developer
        darkroom = Darkroom(editor: editor, developer: developer)
        closeUp = CloseUp(of: editor) { [weak self] pixels in await self?.take(pixels) }
    }

    /// To be told where on its stage the picture shows, in pixels. Nil while that is not for long.
    func look(at place: CGRect?) {
        guard !isClosed, let scene else { return }
        let sight = place.flatMap { scene.sight(at: $0, on: stage) }.flatMap { isLarger(than: scene) ? $0 : nil }
        guard sight != self.sight else { return }
        self.sight = sight
        closeUp?.show(sight)
        // What was read may show only in part, or not at all.
        guard let sight, following == nil, closeUp?.serves(sight) == true else { return }
        if scene.closeUp?.cut.contains(sight.area) != true { rest() }
    }

    private func isLarger(than scene: DevelopScene) -> Bool {
        if let hasMore { return hasMore }
        let more = editor.crop().crop.width > Double(scene.framing.width) * Sight.enlarged
        hasMore = more
        return more
    }

    private func take(_ pixels: CloseUpPixels?) async {
        guard !isClosed else { return }
        await darkroom.take(pixels)
        changed()
    }

    /// What part of the picture is at a point of its view of a size, 0 to 1 across and down; nil beside it. It fits in there
    /// unless it is `shown` elsewhere.
    func part(at point: CGPoint, on size: CGSize, shown: CGRect? = nil) -> CGPoint? {
        guard let scene, size.width > 0, stage.width > 0 else { return nil }
        let density = Double(stage.width) / size.width
        let place = shown ?? scene.place(on: stage).rectangle.applying(CGAffineTransform(scaleX: 1 / density, y: 1 / density))
        let part = CGPoint(x: (point.x - place.minX) / place.width, y: (point.y - place.minY) / place.height)
        return CGRect(x: 0, y: 0, width: 1, height: 1).contains(part) ? part : nil
    }

    /// To be told of every change of the edit.
    func changed() {
        isStale = true
        resting?.cancel()
        if !isClosed { closeUp?.followRetouch() }
        guard !isClosed, following == nil, stage.width > 0, stage.height > 0 else { return }
        following = Task { [weak self] in await self?.follow() }
    }

    /// Nothing shows any more, also not what is being made.
    func close() {
        isClosed = true
        following?.cancel()
        resting?.cancel()
        closeUp?.close()
    }

    /// Gets the photo in all the colours the server draws from. A server that is not ready is asked again for a while.
    func widen() async {
        let editor = editor
        for _ in 0..<Self.patience {
            switch try? await blocking({ editor.widen() }) {
            case .widened:
                await darkroom.forgetPhoto()
                return changed()
            case .making:
                guard (try? await Task.sleep(for: .seconds(1))) != nil else { return }
            case .done, nil: return
            }
        }
    }

    private func follow() async {
        while isStale, !Task.isCancelled {
            isStale = false
            await show(.coarse)
        }
        following = nil
        // By itself, for the next change has to find nobody asleep.
        rest()
    }

    /// Makes a fine picture unless something changes soon.
    private func rest() {
        resting?.cancel()
        guard !isClosed else { return }
        resting = Task { [weak self] in
            guard (try? await Task.sleep(for: Self.pause)) != nil else { return }
            await self?.show(.fine)
        }
    }

    private func show(_ detail: Detailing) async {
        do throws(DrawingProblem) {
            let scene = try await darkroom.scene(detail, plain: isPlain, on: stage, enlarged: enlargement, sight: sight)
            guard !Task.isCancelled else { return }
            self.scene = scene
            problem = nil
        } catch {
            problem = error
        }
    }
}
