import AVFoundation
import EleaEngine
import SwiftUI
import UIKit

/// One photo or video of the viewer, which fingers enlarge and move about.
final class PhotoPage: UIViewController {
    private static let most: CGFloat = 8
    /// What a double tap enlarges to.
    private static let closeUp: CGFloat = 2.5

    private(set) var photo: Photo
    /// What plays over the picture, which stays until the first frame is there.
    var playback: Playback? {
        didSet {
            guard playback !== oldValue else { return }
            film.player = playback?.player
            film.isHidden = playback == nil
            setNeedsUpdateProperties()
        }
    }
    /// Whether the picture for a whole screen could not be had.
    private(set) var isPreview = false { didSet { if isPreview != oldValue { onPreview() } } }
    var onPreview: () -> Void = {}
    var onTap: () -> Void = {}
    /// The photo is held, or no longer.
    var onHold: (Bool) -> Void = { _ in }

    /// Where the photo is on the page, for what lies on it.
    let spot = PhotoSpot()
    /// Puts a frame around somebody, for which a finger no longer does anything else.
    var framer: Framer? {
        didSet {
            guard framer !== oldValue else { return }
            for gesture in [twice, hold] { gesture.isEnabled = framer == nil }
            drag.isEnabled = framer != nil
        }
    }

    private let pictures: any PictureSource
    private let twice = UITapGestureRecognizer()
    private let hold = UILongPressGestureRecognizer()
    private let drag = UIPanGestureRecognizer()
    private var overlay: UIViewController?
    private var follower: CADisplayLink?
    private let scroll = ZoomView()
    private let picture = PictureView()
    private let film = AVPlayerLayer()
    private let spinner = UIActivityIndicatorView(style: .large)
    private var loading: Task<Void, Never>?
    private var waiting: Task<Void, Never>?

    init(photo: Photo, thumbnail: UIImage?, pictures: any PictureSource) {
        self.photo = photo
        self.pictures = pictures
        super.init(nibName: nil, bundle: nil)
        picture.image = thumbnail
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) { fatalError("made in code only") }

    isolated deinit {
        loading?.cancel()
        waiting?.cancel()
    }

    var isEnlarged: Bool { scroll.zoomScale > scroll.minimumZoomScale + 0.01 }

    /// Where the photo is, in the coordinates of `view`.
    func place(in view: UIView) -> CGRect { picture.convert(picture.bounds, to: view) }

    override func loadView() { view = scroll }

    /// Puts `overlay` over the page. It stays where it is while the photo moves below it, as `spot` tells.
    func cover(with overlay: UIViewController) {
        self.overlay = overlay
        addChild(overlay)
        overlay.view.backgroundColor = .clear
        overlay.view.translatesAutoresizingMaskIntoConstraints = false
        scroll.addSubview(overlay.view)
        let frame = scroll.frameLayoutGuide
        NSLayoutConstraint.activate([
            overlay.view.topAnchor.constraint(equalTo: frame.topAnchor),
            overlay.view.bottomAnchor.constraint(equalTo: frame.bottomAnchor),
            overlay.view.leadingAnchor.constraint(equalTo: frame.leadingAnchor),
            overlay.view.trailingAnchor.constraint(equalTo: frame.trailingAnchor),
        ])
        overlay.didMove(toParent: self)
    }

    private func locate() {
        guard overlay != nil else { return }
        // On the way from one size to another only what is shown knows where it is.
        let isMoving = follower != nil
        let content = isMoving ? picture.layer.presentation() ?? picture.layer : picture.layer
        let window = isMoving ? scroll.layer.presentation() ?? scroll.layer : scroll.layer
        let photo = content.frame.offsetBy(dx: -window.bounds.minX, dy: -window.bounds.minY)
        if photo != spot.photo { spot.photo = photo }
    }

    private func follow() {
        guard overlay != nil, follower == nil else { return }
        let follower = CADisplayLink(target: self, selector: #selector(followed))
        follower.add(to: .main, forMode: .common)
        self.follower = follower
    }

    @objc private func followed() { locate() }

    private func stopFollowing() {
        follower?.invalidate()
        follower = nil
        locate()
    }

    override func viewDidDisappear(_ animated: Bool) {
        super.viewDidDisappear(animated)
        stopFollowing()
    }

    override func viewDidLoad() {
        super.viewDidLoad()
        scroll.delegate = self
        scroll.content = picture
        scroll.maximumZoomScale = Self.most
        scroll.contentInsetAdjustmentBehavior = .never
        scroll.showsVerticalScrollIndicator = false
        scroll.showsHorizontalScrollIndicator = false
        scroll.decelerationRate = .fast
        picture.contentMode = .scaleAspectFill
        picture.clipsToBounds = true
        picture.isUserInteractionEnabled = true
        picture.isAccessibilityElement = true
        picture.accessibilityTraits = .image
        picture.accessibilityHint = String(localized: .controlsToggle)
        picture.onActivate = { [weak self] in self?.onTap() }
        picture.layer.addSublayer(film)
        film.videoGravity = .resizeAspect
        film.isHidden = true
        // Below what covers the page already.
        scroll.insertSubview(picture, at: 0)
        spinner.color = .white
        spinner.layer.shadowOpacity = 0.5
        spinner.layer.shadowRadius = 4
        spinner.layer.shadowOffset = .zero

        twice.addTarget(self, action: #selector(tappedTwice))
        twice.numberOfTapsRequired = 2
        let once = UITapGestureRecognizer(target: self, action: #selector(tapped))
        once.require(toFail: twice)
        hold.addTarget(self, action: #selector(held))
        drag.addTarget(self, action: #selector(dragged))
        drag.maximumNumberOfTouches = 1
        drag.isEnabled = false
        drag.delegate = self
        // A finger that takes hold of nothing moves the photo.
        scroll.panGestureRecognizer.require(toFail: drag)
        for gesture in [twice, once, hold, drag] { scroll.addGestureRecognizer(gesture) }
        describe()
        load()
    }

    override func viewDidLayoutSubviews() {
        super.viewDidLayoutSubviews()
        scroll.fit(ratio: CGFloat(photo.ratio))
        CATransaction.begin()
        CATransaction.setDisableActions(true)
        film.frame = picture.bounds
        CATransaction.commit()
        let page = CGRect(origin: .zero, size: scroll.bounds.size)
        // Not those of the page, which has others while it comes in from the side.
        let free = page.inset(by: view.window?.safeAreaInsets ?? .zero).insetBy(dx: PhotoViewer.margin, dy: PhotoViewer.barRoom)
        if spot.page != page { spot.page = page }
        if spot.free != free { spot.free = free }
        locate()
    }

    override func updateProperties() {
        super.updateProperties()
        waiting?.cancel()
        guard playback?.phase == .loading else {
            spinner.removeFromSuperview()
            return
        }
        waiting = Task { [weak self] in
            // Most are there at once; a spinner would only flash.
            try? await Task.sleep(for: .seconds(0.5))
            guard !Task.isCancelled, let self else { return }
            // Not in what is enlarged, but over it.
            view.superview?.addSubview(spinner)
            spinner.center = view.center
            spinner.startAnimating()
        }
    }

    /// The photo as it is now, whose picture is another if its version is.
    func show(_ photo: Photo) {
        guard photo != self.photo else { return }
        let isSame = photo.version == self.photo.version
        self.photo = photo
        guard isViewLoaded else { return }
        describe()
        view.setNeedsLayout()
        if !isSame { load() }
    }

    /// Asks once more for what could not be had.
    func retry() { if isPreview { load() } }

    private func describe() {
        picture.backgroundColor = UIColor(hex: photo.color)
        picture.accessibilityLabel = photo.spoken
    }

    private func load() {
        loading?.cancel()
        loading = Task { [weak self, pictures, photo] in
            let kept = await pictures.kept(photo.key, .screen)
            guard !Task.isCancelled else { return }
            self?.take(kept)
            if kept?.isCurrent(for: photo.version) == true { return }
            let fetched = await pictures.fetched(photo.key, .screen)
            guard !Task.isCancelled else { return }
            self?.take(fetched)
            self?.isPreview = fetched == nil
        }
    }

    private func take(_ picture: LoadedPicture?) {
        guard let picture else { return }
        self.picture.image = picture.image
        isPreview = false
    }

    @objc private func tapped(_ gesture: UITapGestureRecognizer) {
        if let framer { framer.tap(at: gesture.location(in: overlay?.view)) } else { onTap() }
    }

    @objc private func dragged(_ gesture: UIPanGestureRecognizer) {
        guard let (start, distance) = way(of: gesture) else { return }
        if gesture.state == .began || gesture.state == .changed { framer?.drag(from: start, by: distance) }
    }

    /// Where on the page a finger came down, and how far it went.
    private func way(of drag: UIPanGestureRecognizer) -> (start: CGPoint, distance: CGSize)? {
        guard let page = overlay?.view else { return nil }
        let (now, way) = (drag.location(in: page), drag.translation(in: page))
        return (CGPoint(x: now.x - way.x, y: now.y - way.y), CGSize(width: way.x, height: way.y))
    }

    @objc private func tappedTwice(_ gesture: UITapGestureRecognizer) {
        follow()
        guard !isEnlarged else { return scroll.setZoomScale(1, animated: true) }
        let point = gesture.location(in: picture)
        let size = CGSize(width: scroll.bounds.width / Self.closeUp, height: scroll.bounds.height / Self.closeUp)
        let area = CGRect(origin: CGPoint(x: point.x - size.width / 2, y: point.y - size.height / 2), size: size)
        scroll.zoom(to: area, animated: true)
    }

    @objc private func held(_ gesture: UILongPressGestureRecognizer) {
        switch gesture.state {
        case .began: onHold(true)
        case .ended, .cancelled, .failed: onHold(false)
        default: break
        }
    }
}

extension PhotoPage: UIScrollViewDelegate {
    func viewForZooming(in scrollView: UIScrollView) -> UIView? { picture }
    func scrollViewDidScroll(_ scrollView: UIScrollView) { locate() }
    func scrollViewDidZoom(_ scrollView: UIScrollView) { locate() }
    func scrollViewWillBeginZooming(_ scrollView: UIScrollView, with view: UIView?) { follow() }
    func scrollViewDidEndZooming(_ scrollView: UIScrollView, with view: UIView?, atScale scale: CGFloat) { stopFollowing() }
}

extension PhotoPage: UIGestureRecognizerDelegate {
    func gestureRecognizerShouldBegin(_ gesture: UIGestureRecognizer) -> Bool {
        guard gesture === drag else { return true }
        return way(of: drag).map { framer?.grasp(at: $0.start) == true } ?? false
    }
}

private final class PictureView: UIImageView {
    var onActivate: () -> Void = {}

    override func accessibilityActivate() -> Bool {
        onActivate()
        return true
    }
}

/// Keeps what it enlarges in the middle while that is smaller than the window.
private final class ZoomView: UIScrollView {
    var content: UIView?
    /// What the content was last fitted to.
    private var fitted: (window: CGSize, size: CGSize)?

    /// Shows the content, of this shape, as large as the window allows.
    func fit(ratio: CGFloat) {
        guard let content, bounds.width > 0, bounds.height > 0, ratio > 0 else { return }
        let width = min(bounds.width, bounds.height * ratio)
        let size = CGSize(width: width, height: width / ratio)
        guard fitted?.window != bounds.size || fitted?.size != size else { return }
        fitted = (bounds.size, size)
        zoomScale = 1
        content.frame = CGRect(origin: .zero, size: size)
        contentSize = size
        setNeedsLayout()
    }

    override func layoutSubviews() {
        super.layoutSubviews()
        content?.center = CGPoint(x: max(contentSize.width, bounds.width) / 2, y: max(contentSize.height, bounds.height) / 2)
    }
}
