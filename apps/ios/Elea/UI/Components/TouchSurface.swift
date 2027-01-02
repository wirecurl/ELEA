import SwiftUI

/// A clear surface that a recognizer of ours watches. A view of its own, for one that SwiftUI puts into the page tells
/// where fingers are on that.
struct TouchSurface<Recognizer: UIGestureRecognizer>: UIViewRepresentable {
    let make: () -> Recognizer
    var update: (Recognizer) -> Void = { _ in }

    func makeUIView(context: Context) -> UIView {
        let view = UIView()
        view.isMultipleTouchEnabled = true
        view.addGestureRecognizer(make())
        return view
    }

    func updateUIView(_ view: UIView, context: Context) {
        if let recognizer = view.gestureRecognizers?.first as? Recognizer { update(recognizer) }
    }
}
