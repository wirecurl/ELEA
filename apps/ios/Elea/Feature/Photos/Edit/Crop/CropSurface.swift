import SwiftUI

/// A clear surface that tells what fingers do to the crop below it. A view of its own, for a recognizer that SwiftUI puts
/// into the page tells where fingers are on that.
struct CropSurface: UIViewRepresentable {
    let hands: CropHands

    func makeUIView(context: Context) -> UIView {
        let view = UIView()
        view.isMultipleTouchEnabled = true
        view.addGestureRecognizer(CropRecognizer(hands))
        return view
    }

    func updateUIView(_ view: UIView, context: Context) {}
}

final class CropRecognizer: UIGestureRecognizer {
    private let hands: CropHands
    private var fingers: CropFingers<UITouch>?

    init(_ hands: CropHands) {
        self.hands = hands
        super.init(target: nil, action: nil)
    }

    override func touchesBegan(_ touches: Set<UITouch>, with event: UIEvent) {
        if fingers == nil, let touch = touches.first {
            fingers = CropFingers(hands, touch, at: touch.location(in: view))
            state = .began
        }
        follow(event)
    }

    override func touchesMoved(_ touches: Set<UITouch>, with event: UIEvent) { follow(event) }
    override func touchesEnded(_ touches: Set<UITouch>, with event: UIEvent) { lift(from: event, to: .ended) }
    override func touchesCancelled(_ touches: Set<UITouch>, with event: UIEvent) { lift(from: event, to: .cancelled) }

    override func reset() {
        super.reset()
        leave()
    }

    private func follow(_ event: UIEvent) {
        fingers?.move(to: pressed(event), at: event.timestamp)
        if state == .began || state == .changed { state = .changed }
    }

    private func lift(from event: UIEvent, to end: State) {
        let left = pressed(event)
        if !left.isEmpty { return follow(event) }
        leave()
        state = end
    }

    private func leave() {
        fingers?.end()
        fingers = nil
    }

    private func pressed(_ event: UIEvent) -> [UITouch: CGPoint] {
        let touches = (event.touches(for: self) ?? []).filter { $0.phase != .ended && $0.phase != .cancelled }
        return Dictionary(uniqueKeysWithValues: touches.map { ($0, $0.location(in: view)) })
    }
}
