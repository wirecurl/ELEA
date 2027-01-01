import EleaEngine
import SwiftUI

/// The frame on the photo while it is put or changed, for which `PhotoPage` tells the fingers.
struct FaceStage: View {
    /// How far one action of VoiceOver moves the frame or its sides.
    private static let step: CGFloat = 16

    let framer: Framer

    var body: some View {
        let spot = framer.spot
        let shown = framer.frame?.on(spot.photo)
        Canvas { context, size in
            var shade = Path(CGRect(origin: .zero, size: size))
            if let shown { shade.addRect(shown) }
            context.fill(shade, with: .color(.black.opacity(shown == nil ? 0.3 : 0.5)), style: FillStyle(eoFill: true))
            for other in framer.others { context.strokeFrame(other.on(spot.photo), isDashed: true) }
            guard let shown else { return }
            context.strokeFrame(shown, isDashed: false, width: 2)
            for corner in shown.corners {
                context.fill(Path(ellipseIn: CGRect(around: corner, radius: 10)), with: .color(Palette.markEdge))
                context.fill(Path(ellipseIn: CGRect(around: corner, radius: 8)), with: .color(Palette.mark))
            }
        }
        .accessibilityElement()
        .accessibilityLabel(Text(.faceEditor))
        .accessibilityValue(place)
        .accessibilityActions {
            if framer.frame == nil {
                action(.faceEditorMiddle) { framer.putInTheMiddle() }
            } else {
                action(.moveLeft) { framer.move(by: CGSize(width: -Self.step, height: 0)) }
                action(.moveRight) { framer.move(by: CGSize(width: Self.step, height: 0)) }
                action(.moveUp) { framer.move(by: CGSize(width: 0, height: -Self.step)) }
                action(.moveDown) { framer.move(by: CGSize(width: 0, height: Self.step)) }
                action(.makeLarger) { framer.grow(by: Self.step) }
                action(.makeSmaller) { framer.grow(by: -Self.step) }
            }
        }
    }

    private func action(_ name: LocalizedStringResource, _ action: @escaping () -> Void) -> some View {
        Button(action: action) { Text(name) }
    }

    private var place: Text {
        guard let frame = framer.frame else { return Text(verbatim: "") }
        let parts = [frame.left, frame.top, frame.width, frame.height].map { Int(($0 * 100).rounded()) }
        return Text(.faceEditorPlace(parts[0], parts[1], parts[2], parts[3]))
    }
}

/// What to do while a frame is put, and the ways out.
struct FramingBar: View {
    let isPlaced: Bool
    let isMove: Bool
    let isDone: Bool
    let onCancel: () -> Void
    let onSubmit: () -> Void

    var body: some View {
        VStack(alignment: .leading, spacing: 8) {
            Text(isPlaced ? .faceEditorAdjust : .faceEditorAdd)
                .type(.bodyMedium)
                .foregroundStyle(Palette.text)
                .padding(.horizontal, 8)
                .fixedSize(horizontal: false, vertical: true)
            HStack(spacing: 8) {
                QuietButton(title: .cancel, action: onCancel)
                ActionButton(title: isMove ? .personSave : .faceEditorContinue, action: onSubmit).disabled(!isDone)
            }
        }
        .padding(.init(top: 16, leading: 12, bottom: 12, trailing: 12))
        .glassEffect(.regular, in: .rect(cornerRadius: 32))
        .dynamicTypeSize(...DynamicTypeSize.accessibility1)
    }
}

extension GraphicsContext {
    /// A frame around a face, a light line with a dark edge so that it shows on any photo.
    func strokeFrame(_ frame: CGRect, isDashed: Bool, width: CGFloat = 1.5) {
        let radius = min(8, min(frame.width, frame.height) / 4)
        let path = Path(roundedRect: frame, cornerRadius: radius)
        let dashes: [CGFloat] = isDashed ? [6, 4] : []
        stroke(path, with: .color(Palette.markEdge), style: StrokeStyle(lineWidth: width + 2, dash: dashes))
        stroke(path, with: .color(Palette.mark), style: StrokeStyle(lineWidth: width, dash: dashes))
    }
}

private extension CGRect {
    init(around center: CGPoint, radius: CGFloat) {
        self.init(x: center.x - radius, y: center.y - radius, width: 2 * radius, height: 2 * radius)
    }

    var corners: [CGPoint] {
        [CGPoint(x: minX, y: minY), CGPoint(x: maxX, y: minY), CGPoint(x: minX, y: maxY), CGPoint(x: maxX, y: maxY)]
    }
}
