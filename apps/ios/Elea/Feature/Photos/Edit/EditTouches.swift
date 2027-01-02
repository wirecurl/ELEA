import EleaEngine
import SwiftUI

/// What a finger on the photo does while it is edited: lying still it shows it without light and colour, and it turns a
/// dial going to the side, or does what the tool is for that is on.
struct EditTouches: StageTouches {
    let desk: EditDesk
    let tools: PhotoTools
    /// Nil while the controls have no number.
    let grip: DialGrip?
    let zoom: StageZoom
    /// How a double tap gets there.
    let motion: Animation?

    private static let marks = UISelectionFeedbackGenerator()
    private static let stops = UIImpactFeedbackGenerator(style: .medium)

    func stroke(at point: CGPoint) -> Stroke? {
        if tools.tool == .ranges {
            return place(at: point).flatMap { tools.stroke(at: $0, onTick: Self.feel) }
        }
        return grip.map { DialStroke($0, across: zoom.size.width, onTick: Self.feel) }
    }

    func hold(_ isHeld: Bool) { desk.preview.isPlain = isHeld && desk.state.hasColour }

    func tap(at point: CGPoint) -> Bool {
        guard tools.tool != nil, let place = place(at: point) else { return false }
        tools.tap(at: place)
        return true
    }

    func doubleTap(at point: CGPoint) {
        withAnimation(motion) { zoom.toggle(at: point, density: Double(desk.preview.stage.width) / zoom.size.width) }
    }

    func pinch(_ pinch: Pinch) { zoom.follow(pinch) }

    /// In what the edit leaves of the photo.
    private func place(at point: CGPoint) -> CGPoint? { desk.preview.part(at: point, on: zoom.size, shown: zoom.place) }

    private static func feel(_ tick: Marks.Tick) {
        switch tick {
        case .mark: marks.selectionChanged()
        case .stop: stops.impactOccurred()
        }
    }
}
