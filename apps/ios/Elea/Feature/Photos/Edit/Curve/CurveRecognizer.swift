import UIKit

/// Follows one finger on a tone curve, and leaves what it does elsewhere to a list around that.
final class CurveRecognizer: UIGestureRecognizer {
    /// How far a finger that holds nothing strays while it still taps.
    private static let slop: CGFloat = 10

    private let table: CurveTable
    private var finger: UITouch?
    private var start = CGPoint.zero

    init(_ table: CurveTable) {
        self.table = table
        super.init(target: nil, action: nil)
    }

    override func touchesBegan(_ touches: Set<UITouch>, with event: UIEvent) {
        for touch in touches {
            guard finger == nil else {
                ignore(touch, for: event)
                continue
            }
            (finger, start) = (touch, touch.location(in: view))
            guard table.holds(at: start) else { continue }
            table.press(at: start, time: touch.timestamp)
            state = .began
        }
    }

    override func touchesMoved(_ touches: Set<UITouch>, with event: UIEvent) {
        guard let finger else { return }
        let place = finger.location(in: view)
        if state == .possible {
            if hypot(place.x - start.x, place.y - start.y) > Self.slop { state = .failed }
        } else {
            table.move(to: place)
            state = .changed
        }
    }

    override func touchesEnded(_ touches: Set<UITouch>, with event: UIEvent) {
        guard let finger else { return }
        if state == .possible { table.press(at: start, time: finger.timestamp) }
        state = .ended
    }

    override func touchesCancelled(_ touches: Set<UITouch>, with event: UIEvent) {
        state = state == .possible ? .failed : .cancelled
    }

    override func reset() {
        super.reset()
        table.release(time: finger?.timestamp ?? 0)
        finger = nil
    }
}
