import EleaEngine
import Metal
import QuartzCore
import SwiftUI

/// Shows the picture of an edit, or the whole photo below its crop.
struct EditStage: UIViewRepresentable {
    let preview: EditPreview
    var spread: SpreadPhoto?
    /// Where the picture is while it is larger than fitting.
    var enlarged: CGRect?

    func makeUIView(context: Context) -> EditStageView { EditStageView(preview: preview) }

    func updateUIView(_ view: EditStageView, context: Context) {
        (view.scene, view.spread, view.enlarged) = (preview.scene, spread, enlarged)
    }

    static func dismantleUIView(_ view: EditStageView, coordinator: ()) { view.stop() }
}

/// Draws with the beat of the screen, and only what is new. While the graphics chip is behind, pictures are left out.
final class EditStageView: UIView {
    override class var layerClass: AnyClass { CAMetalLayer.self }

    var scene: DevelopScene? {
        didSet { needsPicture() }
    }

    var spread: SpreadPhoto? {
        didSet { if spread != oldValue { needsPicture() } }
    }

    var enlarged: CGRect? {
        didSet { if enlarged != oldValue { needsPicture() } }
    }

    private let preview: EditPreview
    private var beat: CADisplayLink?
    private var underway = 0

    /// How many pictures the graphics chip has at most; of the three there are, one is on the screen.
    private static let most = 2

    init(preview: EditPreview) {
        self.preview = preview
        super.init(frame: .zero)
        isOpaque = false
        if let layer = layer as? CAMetalLayer {
            layer.device = preview.developer.device
            layer.pixelFormat = Developer.format
            layer.colorspace = CGColorSpace(name: CGColorSpace.sRGB)
            layer.isOpaque = false
        }
        let beat = CADisplayLink(target: self, selector: #selector(draw(on:)))
        beat.isPaused = true
        beat.preferredFrameRateRange = CAFrameRateRange(minimum: 60, maximum: 120, preferred: 120)
        beat.add(to: .main, forMode: .common)
        self.beat = beat
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) { nil }

    /// The beat holds on to the view until then.
    func stop() {
        beat?.invalidate()
        beat = nil
    }

    override func layoutSubviews() {
        super.layoutSubviews()
        let scale = traitCollection.displayScale
        let size = PixelSize(width: Int(bounds.width * scale), height: Int(bounds.height * scale))
        if size.width > 0, size.height > 0, let layer = layer as? CAMetalLayer {
            layer.contentsScale = scale
            layer.drawableSize = CGSize(width: size.width, height: size.height)
        }
        preview.stage = size
        needsPicture()
    }

    private func needsPicture() {
        beat?.isPaused = false
    }

    @objc private func draw(on beat: CADisplayLink) {
        guard let scene, preview.stage.width > 0 else { return beat.isPaused = true }
        // With the next beat.
        guard underway < Self.most, let drawable = (layer as? CAMetalLayer)?.nextDrawable(),
            let commands = preview.developer.queue.makeCommandBuffer()
        else { return }
        beat.isPaused = true
        if let spread {
            let place = spread.place(on: bounds.size, density: traitCollection.displayScale)
            preview.look(at: nil)
            preview.developer.draw(spread.scene(of: scene), at: place, of: drawable.texture, with: commands)
        } else {
            let density = traitCollection.displayScale
            var rectangle = enlarged?.applying(CGAffineTransform(scaleX: density, y: density)) ?? scene.place(on: preview.stage).rectangle
            // So that a pixel of the photo that is as large as one of the screen is not spread over four.
            rectangle.origin = CGPoint(x: rectangle.minX.rounded(), y: rectangle.minY.rounded())
            preview.look(at: rectangle)
            preview.developer.draw(scene, at: scene.filling(rectangle), of: drawable.texture, with: commands)
        }
        commands.addCompletedHandler { [weak self] _ in
            Task { @MainActor in self?.underway -= 1 }
        }
        underway += 1
        commands.present(drawable)
        commands.commit()
    }
}
