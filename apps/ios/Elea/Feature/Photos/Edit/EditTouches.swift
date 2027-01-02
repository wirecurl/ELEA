import EleaEngine
import UIKit

/// What a finger on the photo does while it is edited: lying still it shows it without light and colour, and it turns a
/// dial going to the side.
struct EditTouches: StageTouches {
    let desk: EditDesk
    /// Nil while the controls have no number.
    let grip: DialGrip?
    let width: CGFloat

    private static let marks = UISelectionFeedbackGenerator()
    private static let stops = UIImpactFeedbackGenerator(style: .medium)

    func stroke(at point: CGPoint) -> Stroke? {
        grip.map {
            DialStroke($0, across: width) { tick in
                switch tick {
                case .mark: Self.marks.selectionChanged()
                case .stop: Self.stops.impactOccurred()
                }
            }
        }
    }

    func hold(_ isHeld: Bool) { desk.preview.isPlain = isHeld && desk.state.hasColour }
}
