import EleaEngine
import UIKit

/// What a finger on the photo does while it is edited: lying still it shows it without light and colour, and it turns a
/// dial going to the side, or does what the tool is for that is on.
struct EditTouches: StageTouches {
    let desk: EditDesk
    let tools: PhotoTools
    /// Nil while the controls have no number.
    let grip: DialGrip?
    /// Of the stage.
    let size: CGSize

    private static let marks = UISelectionFeedbackGenerator()
    private static let stops = UIImpactFeedbackGenerator(style: .medium)

    func stroke(at point: CGPoint) -> Stroke? {
        if tools.tool == .ranges {
            return desk.preview.part(at: point, on: size).flatMap { tools.stroke(at: $0, onTick: Self.feel) }
        }
        return grip.map { DialStroke($0, across: size.width, onTick: Self.feel) }
    }

    func hold(_ isHeld: Bool) { desk.preview.isPlain = isHeld && desk.state.hasColour }

    func tap(at point: CGPoint) {
        if let place = desk.preview.part(at: point, on: size) { tools.tap(at: place) }
    }

    private static func feel(_ tick: Marks.Tick) {
        switch tick {
        case .mark: marks.selectionChanged()
        case .stop: stops.impactOccurred()
        }
    }
}
