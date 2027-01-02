import EleaEngine
import Observation
import SwiftUI

/// What takes its place from the photo: the white balance from a tap, and the colour ranges from a finger that goes up or
/// down over what they change.
@Observable
final class PhotoTools {
    enum Tool {
        case white, ranges
    }

    private(set) var tool: Tool?
    /// What of a colour a finger changes.
    var part = ColourPart.saturation
    /// The hues whose sliders show.
    var range = ColourRange.red
    /// The ranges of what was touched last: none where there is no colour, nil before that.
    private(set) var aimed: [ColourRange]?
    /// Why nothing came of the last tap.
    private(set) var problem: Picking?

    @ObservationIgnored private let desk: EditDesk

    init(_ desk: EditDesk) { self.desk = desk }

    func turn(_ tool: Tool, isOn: Bool) {
        self.tool = isOn ? tool : nil
        (aimed, problem) = (nil, nil)
    }

    /// What turns a tool on and off.
    func action(_ tool: Tool, icon: ImageResource, name: LocalizedStringResource) -> IconAction {
        let isOn = self.tool == tool
        return IconAction(icon: icon, name: name, isOn: isOn) { self.turn(tool, isOn: !isOn) }
    }

    func stop() { (tool, aimed, problem) = (nil, nil, nil) }

    /// What to do on the photo, or what came of it.
    var told: String? {
        switch tool {
        case .white:
            String(localized: problem?.told ?? .editWhiteAbout)
        case .ranges:
            if let aimed {
                aimed.isEmpty ? String(localized: .editAimColourless) : aimed.map { String(localized: $0.name) }.joined(separator: ", ")
            } else {
                String(localized: .editAimAbout)
            }
        case nil: nil
        }
    }

    /// What a finger changes of the colour it is on.
    var grip: DialGrip? { aimed?.first.map { desk.grip(of: .range(range: $0, part: part)) } }

    /// Makes grey what is at a place, 0 to 1 across and down the photo.
    func tap(at place: CGPoint) {
        switch tool {
        case .white:
            let came = desk.pickWhite(at: place)
            if came == .picked { stop() } else { problem = came }
        case .ranges: aim(at: place)
        case nil: break
        }
    }

    /// What a finger does from there on; nil where there is no colour.
    func stroke(at place: CGPoint, onTick: @escaping (Marks.Tick) -> Void) -> Stroke? {
        aim(at: place)
        return aimed?.first.map { AimStroke(desk, .range(range: $0, part: part), onTick: onTick) }
    }

    private func aim(at place: CGPoint) {
        let found = desk.aim(part, at: place)
        aimed = found
        if let first = found.first { range = first }
    }
}

extension Picking {
    /// Why nothing came of it.
    var told: LocalizedStringResource? {
        switch self {
        case .tooBright: .editWhiteBright
        case .tooDark: .editWhiteDark
        case .tooColourful: .editWhiteColourful
        case .picked, .beside: nil
        }
    }
}

/// Changes the colour ranges that are aimed at by the way a finger goes up or down, all of it in one step.
final class AimStroke: Stroke {
    /// How far a finger goes for one step.
    private static let way: CGFloat = 2

    private let desk: EditDesk
    /// What is changed the most.
    private let grip: DialGrip
    private let onTick: (Marks.Tick) -> Void
    private var takeBack: () -> Void = {}
    private var start: CGFloat = 0
    private var value: Double

    init(_ desk: EditDesk, _ amount: Amount, onTick: @escaping (Marks.Tick) -> Void) {
        self.desk = desk
        self.onTick = onTick
        grip = desk.grip(of: amount)
        value = grip.value()
    }

    func begin(at point: CGPoint) {
        start = point.y
        takeBack = desk.remember()
    }

    func move(to point: CGPoint, isSure: Bool) {
        // Another finger can undo what it changes meanwhile.
        guard grip.value() == value else { return }
        desk.recolour { $0.moveAimed(by: (start - point.y) / Self.way) }
        let now = grip.value()
        if isSure, let tick = grip.dial.marks.tick(from: value, to: now) { onTick(tick) }
        value = now
    }

    func end() { desk.letGo() }

    func cancel() { takeBack() }
}
