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
    }

    /// What part of the picture is at a point of its view of a size, 0 to 1 across and down; nil beside it.
    func part(at point: CGPoint, on size: CGSize) -> CGPoint? {
        guard let scene, size.width > 0, stage.width > 0 else { return nil }
        let (place, density) = (scene.place(on: stage), Double(stage.width) / size.width)
        let part = CGPoint(
            x: (point.x * density - Double(place.left)) / Double(place.size.width),
            y: (point.y * density - Double(place.top)) / Double(place.size.height)
        )
        return CGRect(x: 0, y: 0, width: 1, height: 1).contains(part) ? part : nil
    }

    /// To be told of every change of the edit.
    func changed() {
        isStale = true
        resting?.cancel()
        guard !isClosed, following == nil, stage.width > 0, stage.height > 0 else { return }
        following = Task { [weak self] in await self?.follow() }
    }

    /// Nothing shows any more, also not what is being made.
    func close() {
        isClosed = true
        following?.cancel()
        resting?.cancel()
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
        guard !isClosed else { return }
        // By itself, for the next change has to find nobody asleep.
        resting = Task { [weak self] in
            guard (try? await Task.sleep(for: Self.pause)) != nil else { return }
            await self?.show(.fine)
        }
    }

    private func show(_ detail: Detailing) async {
        do throws(DrawingProblem) {
            let scene = try await darkroom.scene(detail, plain: isPlain, on: stage)
            guard !Task.isCancelled else { return }
            self.scene = scene
            problem = nil
        } catch {
            problem = error
        }
    }
}
