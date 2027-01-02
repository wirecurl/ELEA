import EleaEngine
import SwiftUI

/// Shows over the photo where the chosen mask is, and what of it a finger can drag.
struct MaskStage: View {
    let masking: Masking
    /// Of the photo on the stage.
    let place: CGRect

    private static let faint = 0.7

    var body: some View {
        let area = masking.area
        let (shape, others) = masking.showsLines ? (shape, masking.otherOutlines.map { MaskShape($0, in: place) }) : (nil, [])
        let painted = masking.painted
        let sized = masking.isSizing ? masking.brush : nil
        Canvas { context, size in
            var inside = context
            inside.clip(to: Path(place))
            if let area {
                var image = context.resolve(Image(decorative: area, scale: 1).renderingMode(.template))
                image.shading = .color(Palette.masked)
                inside.draw(image, in: place)
            }
            for other in others { inside.drawFaintly(other) }
            if let painted { context.drawRing(at: painted.finger, radius: painted.radius, softness: masking.brush.softness) }
            if let sized {
                // In the middle of what shows of the photo.
                let shown = place.intersection(CGRect(origin: .zero, size: size))
                let middle = CGPoint(x: shown.midX, y: shown.midY)
                context.drawRing(at: middle, radius: masking.reach(at: middle, in: place), softness: sized.softness)
            }
            guard let shape else { return }
            for (index, line) in shape.lines.enumerated() {
                inside.drawLine(Path(through: line, isClosed: shape.isClosed), isDashed: index > 0)
            }
            inside.drawLine(Path(through: shape.stem), isDashed: false)
            for (index, handle) in shape.handles.enumerated() { context.drawHandle(at: handle.point, radius: index == 0 ? 9 : 6) }
        }
        .clipped()
        .allowsHitTesting(false)
        .accessibilityHidden(true)
        .onChange(of: masking.wished, initial: true) { masking.follow(masking.wished) }
    }

    private var shape: MaskShape? { masking.outline.map { MaskShape($0, in: place) } }
}

private extension GraphicsContext {
    /// A thin line on a wider one that is its edge. What fades does so between dashed ones.
    func drawLine(_ path: Path, isDashed: Bool) {
        stroke(path, with: .color(Palette.markEdge), lineWidth: 3)
        stroke(path, with: .color(Palette.mark), style: StrokeStyle(lineWidth: 1.5, dash: isDashed ? [6, 5] : []))
    }

    func drawHandle(at point: CGPoint, radius: CGFloat) {
        for (colour, radius) in [(Palette.markEdge, radius + 1), (Palette.mark, radius)] {
            fill(
                Path(ellipseIn: CGRect(x: point.x - radius, y: point.y - radius, width: 2 * radius, height: 2 * radius)),
                with: .color(colour)
            )
        }
    }

    /// How large a brush is, and up to where it paints in full.
    func drawRing(at point: CGPoint, radius: CGFloat, softness: Double) {
        let ring = { (radius: CGFloat) in
            Path(ellipseIn: CGRect(x: point.x - radius, y: point.y - radius, width: 2 * radius, height: 2 * radius))
        }
        drawLine(ring(radius), isDashed: false)
        let whole = radius * (1 - softness / 100)
        guard softness > 0, whole > 0 else { return }
        stroke(ring(whole), with: .color(Palette.mark), style: StrokeStyle(lineWidth: 1, dash: [4, 4]))
    }

    /// A shape beside the one that is held: from where to where a gradient fades, or the edge of a circle.
    func drawFaintly(_ shape: MaskShape) {
        let lines = shape.isClosed ? shape.lines.prefix(1) : shape.lines.dropFirst()
        for (colour, width) in [(Palette.markEdge, 2.0), (Palette.mark, 1)] {
            for line in lines {
                stroke(Path(through: line, isClosed: shape.isClosed), with: .color(colour.opacity(0.7)), lineWidth: width)
            }
        }
    }
}

private extension Path {
    init(through points: [CGPoint], isClosed: Bool = false) {
        self.init { path in
            path.addLines(points)
            if isClosed { path.closeSubpath() }
        }
    }
}

/// The handles of the chosen mask for VoiceOver, which moves them by its actions.
struct MaskForReaders: View {
    let masking: Masking
    let place: CGRect

    private static let target: CGFloat = 44
    /// How much of the longer side of what shows one action moves a handle by, and how many degrees it turns a circle.
    private static let step: CGFloat = 0.05
    private static let turn = 15.0

    var body: some View {
        if let outline = masking.outline, !masking.paints {
            let shape = MaskShape(outline, in: place)
            ZStack {
                ForEach(Array(zip(outline.handles, shape.handles)), id: \.0.grip) { handle, shown in
                    Color.clear
                        .frame(width: Self.target, height: Self.target)
                        .accessibilityElement()
                        .accessibilityLabel(Text(handle.grip.name))
                        .accessibilityValue(value(of: handle))
                        .accessibilityActions { actions(of: handle) }
                        .position(shown.point)
                }
            }
            .allowsHitTesting(false)
        }
    }

    private func value(of handle: MaskHandle) -> Text {
        if handle.grip == .turn {
            return Text(.editDegrees((masking.alone?.circle?.angle ?? 0).formatted(.number.precision(.fractionLength(0...1)))))
        }
        return Text(.editMaskPlace(Int((handle.at.x * 100).rounded()), Int((handle.at.y * 100).rounded())))
    }

    @ViewBuilder
    private func actions(of handle: MaskHandle) -> some View {
        if handle.grip == .turn {
            Button(action: { masking.turn(by: -Self.turn) }, label: { Text(.actionTurnLeft) })
            Button(action: { masking.turn(by: Self.turn) }, label: { Text(.actionTurnRight) })
        } else {
            action(.moveLeft, handle, across: -1, down: 0)
            action(.moveRight, handle, across: 1, down: 0)
            action(.moveUp, handle, across: 0, down: -1)
            action(.moveDown, handle, across: 0, down: 1)
        }
    }

    private func action(_ name: LocalizedStringResource, _ handle: MaskHandle, across: CGFloat, down: CGFloat) -> some View {
        Button {
            let step = Self.step * max(place.width, place.height)
            masking.drag(
                handle.grip,
                to: CGPoint(x: handle.at.x + across * step / place.width, y: handle.at.y + down * step / place.height)
            )
            masking.letGo()
        } label: {
            Text(name)
        }
    }
}

private extension MaskGrip {
    var name: LocalizedStringResource {
        switch self {
        // Nothing but a finger takes hold of the edge.
        case .middle, .edge: .editMaskMove
        case .from: .editMaskFrom
        case .to: .editMaskTo
        case .left: .editMaskLeft
        case .right: .editMaskRight
        case .bottom: .editMaskBottom
        case .turn: .editMaskTurn
        }
    }
}
