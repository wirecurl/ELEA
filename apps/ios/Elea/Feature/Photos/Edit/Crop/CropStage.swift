import EleaEngine
import SwiftUI

/// The photo in its edit. For cropping all of it shows, with the crop over it for fingers to change.
struct CropStage: View {
    /// Around the crop, beside that of the page, so that its handles stay clear of the edges.
    private static let margin: CGFloat = 20

    let desk: EditDesk
    let table: CropTable
    let zoom: StageZoom
    let isCropping: Bool

    var body: some View {
        let margin = isCropping ? Self.margin : 0
        let enlarged = isCropping ? nil : zoom.place
        let room = CGRect(origin: .zero, size: zoom.size).insetBy(dx: margin, dy: margin)
        Group {
            if room.isEmpty || room.isNull {
                EditStage(preview: desk.preview)
            } else {
                SpreadStage(
                    preview: desk.preview,
                    crop: desk.crop,
                    isMoving: table.isTouched || desk.isReshaping,
                    turned: table.turned,
                    flips: table.flips,
                    lie: enlarged.map { CropLie(of: desk.crop.crop, filling: $0) } ?? table.lie(in: room),
                    openness: isCropping ? 1 : 0,
                    closeness: enlarged == nil ? 0 : 1,
                    turning: table.turned,
                    flipping: table.flips
                )
            }
        }
        .onGeometryChange(for: CGSize.self) {
            $0.size
        } action: {
            zoom.size = $0
        }
        .onChange(of: room, initial: true) { table.room = room }
        .overlay { if isCropping { CropForReaders(desk: desk, table: table, crop: table.lie(in: room).rect(of: desk.crop.crop)) } }
        .sensoryFeedback(.selection, trigger: table.ratios)
    }
}

/// Goes from the photo as it will be to all of it below its crop, and the crop from one place to the next.
private struct SpreadStage: View, Animatable {
    let preview: EditPreview
    let crop: CropState
    let isMoving: Bool
    /// Where a turned or mirrored photo comes to rest.
    let turned: Double
    let flips: Double
    var lie: CropLie
    /// 0 to 1.
    var openness: Double
    /// 1 while it is enlarged, and above 0 on the way there and back. Else it fits, whatever size the stage takes.
    var closeness: Double
    /// On their way to `turned` and `flips`.
    var turning: Double
    var flipping: Double

    typealias Pair = AnimatablePair<Double, Double>

    var animatableData: AnimatablePair<AnimatablePair<Pair, Pair>, AnimatablePair<CGPoint.AnimatableData, Double>> {
        get {
            AnimatablePair(
                AnimatablePair(Pair(lie.scale, openness), Pair(turning, flipping)),
                AnimatablePair(lie.middle.animatableData, closeness)
            )
        }
        set {
            (lie.scale, openness) = (newValue.first.first.first, newValue.first.first.second)
            (turning, flipping) = (newValue.first.second.first, newValue.first.second.second)
            (lie.middle.animatableData, closeness) = (newValue.second.first, newValue.second.second)
        }
    }

    private var swing: Swing { Swing(degrees: turning - turned, across: 1 - 2 * min(abs(flips - flipping), 1)) }

    var body: some View {
        EditStage(
            preview: preview,
            spread: openness > 0 ? SpreadPhoto(crop: crop, lie: lie, swing: swing) : nil,
            enlarged: closeness > 0 ? lie.rect(of: crop.crop) : nil
        )
        .overlay {
            if openness > 0 {
                CropLines(crop: lie.rect(of: crop.crop), isMoving: isMoving, openness: openness).allowsHitTesting(false)
            }
        }
        .clipped()
    }
}

/// Dims what the crop leaves out, less so while something moves, and draws its handles.
private struct CropLines: View {
    let crop: CGRect
    let isMoving: Bool
    let openness: Double

    private static let arm: CGFloat = 22

    var body: some View {
        Canvas { context, size in
            var beside = Path(CGRect(origin: .zero, size: size))
            beside.addRect(crop)
            let veil = 1 - openness * (isMoving ? 0.4 : 0.15)
            context.fill(beside, with: .color(Palette.page.opacity(veil)), style: FillStyle(eoFill: true))
            context.opacity = openness
            if isMoving { context.strokeLine(thirds, 1, edge: 2, opacity: 0.6) }
            context.strokeLine(Path(crop), 1.5, edge: 3)
            context.strokeLine(handles, 5, edge: 7)
        }
    }

    private var thirds: Path {
        Path { path in
            for part in [1, 2] {
                let (x, y) = (crop.minX + crop.width * CGFloat(part) / 3, crop.minY + crop.height * CGFloat(part) / 3)
                path.addLines([CGPoint(x: x, y: crop.minY), CGPoint(x: x, y: crop.maxY)])
                path.addLines([CGPoint(x: crop.minX, y: y), CGPoint(x: crop.maxX, y: y)])
            }
        }
    }

    /// Thick lines at the corners and in the middle of the sides.
    private var handles: Path {
        let arm = min(Self.arm, crop.width / 3, crop.height / 3)
        return Path { path in
            for (x, inward) in [(crop.minX, arm), (crop.maxX, -arm)] {
                for (y, down) in [(crop.minY, arm), (crop.maxY, -arm)] {
                    path.addLines([CGPoint(x: x + inward, y: y), CGPoint(x: x, y: y), CGPoint(x: x, y: y + down)])
                }
                path.addLines([CGPoint(x: x, y: crop.midY - arm / 2), CGPoint(x: x, y: crop.midY + arm / 2)])
            }
            for y in [crop.minY, crop.maxY] {
                path.addLines([CGPoint(x: crop.midX - arm / 2, y: y), CGPoint(x: crop.midX + arm / 2, y: y)])
            }
        }
    }
}

private extension GraphicsContext {
    /// A light line with a dark edge, so that it shows on any photo.
    func strokeLine(_ path: Path, _ width: CGFloat, edge: CGFloat, opacity: Double = 1) {
        for (colour, width) in [(Palette.markEdge, edge), (Palette.mark, width)] {
            stroke(path, with: .color(colour.opacity(opacity)), style: StrokeStyle(lineWidth: width, lineCap: .round, lineJoin: .round))
        }
    }
}

/// The crop as VoiceOver tells it, with a way to move it and to change its size, and each of its sides.
private struct CropForReaders: View {
    let desk: EditDesk
    let table: CropTable
    let crop: CGRect

    private static let target: CGFloat = 44

    var body: some View {
        ZStack {
            Color.clear
                .accessibilityElement()
                .accessibilityLabel(Text(.editCrop))
                .accessibilityValue(place)
                .accessibilityActions {
                    action(.moveLeft) { table.step(across: -1, down: 0) }
                    action(.moveRight) { table.step(across: 1, down: 0) }
                    action(.moveUp) { table.step(across: 0, down: -1) }
                    action(.moveDown) { table.step(across: 0, down: 1) }
                    action(.makeLarger) { table.grow(isLarger: true) }
                    action(.makeSmaller) { table.grow(isLarger: false) }
                }
            side(CropGrip(across: -1, down: 0), .editSideLeft, at: CGPoint(x: crop.minX, y: crop.midY))
            side(CropGrip(across: 0, down: -1), .editSideTop, at: CGPoint(x: crop.midX, y: crop.minY))
            side(CropGrip(across: 1, down: 0), .editSideRight, at: CGPoint(x: crop.maxX, y: crop.midY))
            side(CropGrip(across: 0, down: 1), .editSideBottom, at: CGPoint(x: crop.midX, y: crop.maxY))
        }
        .allowsHitTesting(false)
    }

    private func side(_ grip: CropGrip, _ name: LocalizedStringResource, at point: CGPoint) -> some View {
        Color.clear
            .frame(width: Self.target, height: Self.target)
            .accessibilityElement()
            .accessibilityLabel(Text(name))
            .accessibilityValue(Text(desk.crop.part(of: grip).formatted(.percent.precision(.fractionLength(0)))))
            .accessibilityAdjustableAction { way in
                switch way {
                case .increment: table.step(grip, isForward: true)
                case .decrement: table.step(grip, isForward: false)
                @unknown default: break
                }
            }
            .position(point)
    }

    private func action(_ name: LocalizedStringResource, _ action: @escaping () -> Void) -> some View {
        Button(action: action) { Text(name) }
    }

    private var place: Text {
        let (crop, width, height) = (desk.crop.crop, desk.crop.frameWidth, desk.crop.frameHeight)
        let parts = [crop.left / width, crop.top / height, crop.width / width, crop.height / height].map { Int(($0 * 100).rounded()) }
        return Text(.faceEditorPlace(parts[0], parts[1], parts[2], parts[3]))
    }
}

nonisolated extension CropState {
    /// How far to the right or down a side is, 0 to 1 of the frame.
    func part(of side: CropGrip) -> Double {
        side.across != 0
            ? (crop.left + (side.across > 0 ? crop.width : 0)) / frameWidth : (crop.top + (side.down > 0 ? crop.height : 0)) / frameHeight
    }
}
