import SwiftUI

extension View {
    /// Around what a scroll view holds: keeps the line being written in sight, above the keyboard. SwiftUI leads to a field once,
    /// when it is entered, and does not follow a text that grows past the keyboard.
    func followsCaret() -> some View { background { CaretFollower() } }
}

private struct CaretFollower: UIViewRepresentable {
    func makeUIView(context: Context) -> CaretFollowerView { CaretFollowerView() }
    func updateUIView(_ view: CaretFollowerView, context: Context) {}
}

/// As large as the content it lies behind, so it is laid out again whenever a text got another line.
private final class CaretFollowerView: UIView {
    private static let room: CGFloat = 16

    /// Only for a moment after something was written: the page is the reader's otherwise.
    private var isFollowing = false
    private var ending: Task<Void, Never>?
    /// Where the keyboard is on the screen.
    private var keyboard = CGRect.null

    init() {
        super.init(frame: .zero)
        isUserInteractionEnabled = false
        let center = NotificationCenter.default
        for name in [
            UITextView.textDidBeginEditingNotification, UITextView.textDidChangeNotification,
            UITextField.textDidBeginEditingNotification, UITextField.textDidChangeNotification,
        ] {
            center.addObserver(self, selector: #selector(wrote), name: name, object: nil)
        }
        for name in [UIResponder.keyboardWillChangeFrameNotification, UIResponder.keyboardDidChangeFrameNotification] {
            center.addObserver(self, selector: #selector(keyboardMoved), name: name, object: nil)
        }
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) { nil }

    private var page: UIScrollView? {
        var view = superview
        while let next = view, !(next is UIScrollView) { view = next.superview }
        return view as? UIScrollView
    }

    /// The text being written, if it is on this page.
    private func field(in view: UIView) -> (any UIView & UITextInput)? {
        if view.isFirstResponder { return view as? any UIView & UITextInput }
        return view.subviews.lazy.compactMap { self.field(in: $0) }.first
    }

    @objc private func wrote(_ notice: Notification) {
        if let page, let field = notice.object as? UIView, field.isDescendant(of: page) { follow() }
    }

    @objc private func keyboardMoved(_ notice: Notification) {
        keyboard = notice.userInfo?[UIResponder.keyboardFrameEndUserInfoKey] as? CGRect ?? .null
        if let page, field(in: page) != nil { follow() }
    }

    private func follow() {
        isFollowing = true
        ending?.cancel()
        ending = Task { [weak self] in
            // The text is laid out after it has told of its change.
            await Task.yield()
            self?.bringCaretIntoSight()
            guard (try? await Task.sleep(for: .milliseconds(400))) != nil else { return }
            self?.bringCaretIntoSight()
            self?.isFollowing = false
        }
    }

    override func layoutSubviews() {
        super.layoutSubviews()
        if isFollowing { bringCaretIntoSight() }
    }

    private func bringCaretIntoSight() {
        guard let page, let window, let field = field(in: page), let place = field.selectedTextRange?.end else { return }
        let caret = page.convert(field.caretRect(for: place), from: field)
        guard caret.minY.isFinite, caret.height > 0 else { return }

        let top = page.bounds.minY + page.adjustedContentInset.top
        var bottom = page.bounds.maxY - page.adjustedContentInset.bottom
        let screen = window.screen.coordinateSpace
        // One that floats on an iPad is moved out of the way by hand.
        if !keyboard.isEmpty, keyboard.maxY >= screen.bounds.maxY - 1 {
            bottom = min(bottom, page.convert(keyboard, from: screen).minY)
        }
        // A caret taller than what is left shows its lower end.
        let below = caret.maxY + Self.room - bottom
        let above = min(caret.minY - top, 0)
        let way = below > 0 ? below : above
        guard way != 0 else { return }
        page.setContentOffset(
            CGPoint(x: page.contentOffset.x, y: page.contentOffset.y + way),
            animated: !UIAccessibility.isReduceMotionEnabled
        )
    }
}
