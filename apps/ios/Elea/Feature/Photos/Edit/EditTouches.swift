import EleaEngine
import SwiftUI

/// What a finger on the photo does while it is edited: lying still it shows it without light and colour, and it turns a
/// dial going to the side, or does what the tool is for that is on.
struct EditTouches: StageTouches {
    let desk: EditDesk
    let tools: PhotoTools
    /// Nil while its controls do not show.
    let masking: Masking?
    let search: MaskSearch?
    /// Nil while the controls have no number.
    let grip: DialGrip?
    let zoom: StageZoom
    /// Hears when a finger begins to turn something, and when it is done whether that changed it.
    let onTurn: (Turning) -> Void
    /// How a double tap gets there.
    let motion: Animation?

    private static let marks = UISelectionFeedbackGenerator()
    private static let stops = UIImpactFeedbackGenerator(style: .medium)

    var takesAll: Bool { masking?.paints == true || search?.choice != nil }

    func stroke(at point: CGPoint) -> Stroke? {
        if masking?.picksTint == true || search?.choice != nil { return nil }
        if let masking, masking.paints { return zoom.shown.flatMap { masking.stroke(at: point, in: $0) } }
        if tools.tool == .ranges {
            return place(at: point).flatMap { tools.stroke(at: $0, onTick: Self.feel) }.flatMap(told)
        }
        if let masking, masking.showsLines, let outline = masking.outline, let photo = zoom.shown,
            let held = MaskShape(outline, in: photo).held(at: point)
        {
            return MaskStroke(masking, held, in: photo)
        }
        return grip.map { DialStroke($0, across: zoom.size.width, onTick: Self.feel) }.flatMap(told)
    }

    func hold(_ isHeld: Bool) { desk.preview.isPlain = isHeld && desk.state.hasColour }

    func tap(at point: CGPoint) -> Bool {
        if let search, let choice = search.choice {
            if let person = place(at: point).flatMap(choice.at) { search.choose(person) }
            return true
        }
        if takesAll {
            guard let stroke = stroke(at: point) else { return true }
            stroke.begin(at: point)
            stroke.end()
            return true
        }
        if let masking, masking.picksTint {
            if let place = place(at: point) { masking.pickTint(at: place) }
            return true
        }
        guard tools.tool != nil, let place = place(at: point) else { return false }
        tools.tap(at: place)
        return true
    }

    func doubleTap(at point: CGPoint) {
        withAnimation(motion) { zoom.toggle(at: point, density: Double(desk.preview.stage.width) / zoom.size.width) }
    }

    func pinch(_ pinch: Pinch) { zoom.follow(pinch) }

    private func told(_ stroke: Stroke) -> Stroke? {
        guard let grip = tools.grip ?? grip else { return stroke }
        return ToldStroke(stroke, value: grip.value, onTurn: onTurn)
    }

    /// In what the edit leaves of the photo.
    private func place(at point: CGPoint) -> CGPoint? { desk.preview.part(at: point, on: zoom.size, shown: zoom.place) }

    private static func feel(_ tick: Marks.Tick) {
        switch tick {
        case .mark: marks.selectionChanged()
        case .stop: stops.impactOccurred()
        }
    }
}

enum Turning: Equatable {
    case begun
    case done(isChanged: Bool)
}

/// Tells of what another stroke does.
final class ToldStroke: Stroke {
    let stroke: Stroke
    private let value: () -> Double
    private let onTurn: (Turning) -> Void
    private let before: Double

    init(_ stroke: Stroke, value: @escaping () -> Double, onTurn: @escaping (Turning) -> Void) {
        (self.stroke, self.value, self.onTurn) = (stroke, value, onTurn)
        before = value()
    }

    func begin(at point: CGPoint) {
        stroke.begin(at: point)
        onTurn(.begun)
    }

    func move(to point: CGPoint, isSure: Bool) { stroke.move(to: point, isSure: isSure) }

    func end() {
        stroke.end()
        onTurn(.done(isChanged: value() != before))
    }

    func cancel() {
        stroke.cancel()
        onTurn(.done(isChanged: false))
    }
}
