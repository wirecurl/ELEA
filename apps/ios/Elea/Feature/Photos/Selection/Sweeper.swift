import UIKit

/// Follows a finger over the photos of a grid: moved sideways, or in any direction after it was held. UIKit has a gesture for
/// this, but it never begins on iOS 27, not even in a plain collection view.
final class Sweeper: NSObject {
    /// This close to what covers an end of the grid, the photos begin to move.
    private static let edge: CGFloat = 60
    /// How far they move in a second at most.
    private static let speed: CGFloat = 900
    /// At least as much as lies between photos.
    private static let gap: CGFloat = 4
    /// A finger that is only held moves this little.
    private static let rest: CGFloat = 10

    /// The finger went down on a photo.
    var onBegin: (IndexPath) -> Void = { _ in }
    /// It is over this one.
    var onReach: (IndexPath) -> Void = { _ in }
    var onEnd: () -> Void = {}

    private let photos: UICollectionView
    private let pan = UIPanGestureRecognizer()
    /// Where the finger of the pan went down. The pan says so too late: at its beginning its translation may still be zero.
    private var touched = CGPoint.zero
    private var start: CGPoint?
    private var finger = CGPoint.zero
    private var hasMoved = false
    private var clock: CADisplayLink?

    /// Whether a finger moved sideways is followed; otherwise it scrolls.
    var isEnabled: Bool {
        get { pan.isEnabled }
        set { if pan.isEnabled != newValue { pan.isEnabled = newValue } }
    }

    init(over photos: UICollectionView) {
        self.photos = photos
        super.init()
        pan.addTarget(self, action: #selector(panned))
        pan.maximumNumberOfTouches = 1
        pan.delegate = self
        pan.isEnabled = false
        photos.addGestureRecognizer(pan)
    }

    @objc private func panned() { follow(pan) }

    /// Follows the finger of `gesture`, which began on a photo.
    func follow(_ gesture: UIGestureRecognizer) {
        let place = gesture.location(in: photos.superview)
        switch gesture.state {
        case .began:
            begin(at: gesture === pan ? touched : place)
            if gesture === pan { move(to: place) }
        case .changed: move(to: place)
        default: end()
        }
    }

    func begin(at point: CGPoint) {
        guard let path = path(at: point) else { return }
        (start, finger, hasMoved) = (point, point, false)
        onBegin(path)
    }

    func move(to point: CGPoint) {
        guard let start else { return }
        finger = point
        hasMoved = hasMoved || hypot(point.x - start.x, point.y - start.y) > Self.rest
        guard hasMoved else { return }
        reach()
        if pull == 0 {
            stopClock()
        } else if clock == nil {
            clock = CADisplayLink(target: self, selector: #selector(ticked))
            clock?.add(to: .main, forMode: .common)
        }
    }

    func end() {
        guard start != nil else { return }
        start = nil
        stopClock()
        onEnd()
    }

    private func stopClock() {
        clock?.invalidate()
        clock = nil
    }

    /// Between photos and beside a row it is the nearest one of the row.
    private func reach() {
        let point = photos.convert(finger, from: photos.superview)
        let row = CGRect(x: 0, y: point.y - Self.gap, width: photos.contentSize.width, height: 2 * Self.gap)
        let near = photos.collectionViewLayout.layoutAttributesForElements(in: row)?
            .filter { $0.representedElementCategory == .cell }
            .min { $0.frame.distance(to: point) < $1.frame.distance(to: point) }
        if let near { onReach(near.indexPath) }
    }

    private func path(at point: CGPoint) -> IndexPath? {
        photos.indexPathForItem(at: photos.convert(point, from: photos.superview))
    }

    /// How strongly the finger pulls the photos on, from -1 up to 1 down.
    private var pull: CGFloat {
        let open = photos.frame.inset(by: photos.contentInset)
        if finger.y < open.minY + Self.edge { return max(-1, (finger.y - open.minY) / Self.edge - 1) }
        if finger.y > open.maxY - Self.edge { return min(1, 1 - (open.maxY - finger.y) / Self.edge) }
        return 0
    }

    @objc private func ticked(_ clock: CADisplayLink) { crawl(for: clock.targetTimestamp - clock.timestamp) }

    /// Moves the photos on under the finger.
    func crawl(for time: TimeInterval) {
        let insets = photos.contentInset
        let last = max(-insets.top, photos.contentSize.height + insets.bottom - photos.bounds.height)
        let wanted = min(max(photos.contentOffset.y + pull * Self.speed * time, -insets.top), last)
        guard wanted != photos.contentOffset.y else { return }
        photos.contentOffset.y = wanted
        reach()
    }
}

extension Sweeper: UIGestureRecognizerDelegate {
    func gestureRecognizer(_ gesture: UIGestureRecognizer, shouldReceive touch: UITouch) -> Bool {
        touched = touch.location(in: photos.superview)
        return true
    }

    func gestureRecognizerShouldBegin(_ gesture: UIGestureRecognizer) -> Bool {
        let place = pan.location(in: photos.superview)
        return abs(place.x - touched.x) > abs(place.y - touched.y) && path(at: touched) != nil
    }

    /// Before the photos scroll or the page goes back; from the edge of the screen it still does.
    func gestureRecognizer(_ gesture: UIGestureRecognizer, shouldBeRequiredToFailBy other: UIGestureRecognizer) -> Bool {
        other is UIPanGestureRecognizer && !(other is UIScreenEdgePanGestureRecognizer)
    }
}

private extension CGRect {
    func distance(to point: CGPoint) -> CGFloat {
        hypot(max(minX - point.x, 0, point.x - maxX), max(minY - point.y, 0, point.y - maxY))
    }
}
