import UIKit

/// Tells what fingers do on the photo.
final class StageRecognizer: UIGestureRecognizer {
    /// For the next finger that lands.
    var touches: StageTouches
    private var fingers: StageFingers?
    private var first: UITouch?
    private var places: [UITouch: CGPoint] = [:]
    private var tapped: StageFingers.Tap?
    private var waiting: Task<Void, Never>?

    init(_ touches: StageTouches) {
        self.touches = touches
        super.init(target: nil, action: nil)
    }

    override func touchesBegan(_ touches: Set<UITouch>, with event: UIEvent) {
        if fingers == nil, let touch = touches.first {
            first = touch
            fingers = StageFingers(self.touches, at: touch.location(in: view), time: touch.timestamp, after: tapped)
            wait()
        }
        follow(event)
    }

    override func touchesMoved(_ touches: Set<UITouch>, with event: UIEvent) { follow(event) }

    override func touchesEnded(_ touches: Set<UITouch>, with event: UIEvent) { lift(from: event, isLost: false) }

    override func touchesCancelled(_ touches: Set<UITouch>, with event: UIEvent) { lift(from: event, isLost: true) }

    override func reset() {
        super.reset()
        leave(isLost: true)
    }

    private func follow(_ event: UIEvent) {
        guard let first else { return }
        let before = places
        places = pressed(event)
        fingers?.move(to: first.location(in: view), of: places.count, at: event.timestamp)
        if let pinch = Pinch(from: before, to: places) { touches.pinch(pinch) }
        if state == .possible, fingers?.patience(at: event.timestamp) == nil {
            state = .began
        } else if state != .possible {
            state = .changed
        }
    }

    private func lift(from event: UIEvent, isLost: Bool) {
        places = pressed(event)
        guard places.isEmpty else { return }
        leave(isLost: isLost)
        state = state == .possible ? .failed : isLost ? .cancelled : .ended
    }

    private func pressed(_ event: UIEvent) -> [UITouch: CGPoint] {
        let touches = (event.touches(for: self) ?? []).filter { $0.phase != .ended && $0.phase != .cancelled }
        return Dictionary(uniqueKeysWithValues: touches.map { ($0, $0.location(in: view)) })
    }

    private func leave(isLost: Bool) {
        waiting?.cancel()
        if let fingers { tapped = fingers.leave(isLost: isLost) }
        (fingers, first, waiting, places) = (nil, nil, nil, [:])
    }

    /// A finger that lies still tells nothing.
    private func wait() {
        waiting = Task { [weak self] in
            while let patience = self?.fingers?.patience(at: ProcessInfo.processInfo.systemUptime) {
                if patience == 0 {
                    self?.fingers?.lieStill()
                    self?.state = .began
                    return
                }
                guard (try? await Task.sleep(for: .seconds(patience))) != nil else { return }
            }
        }
    }
}
