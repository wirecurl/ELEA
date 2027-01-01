import EleaEngine
import SwiftUI
import UIKit

/// The photos one by one over the whole screen, which grow out of the grid and go back to it.
final class PhotoViewer: UIViewController {
    /// As wide as the bars get.
    private static let barWidth: CGFloat = 480
    static let margin: CGFloat = 12
    /// What each bar takes of the height with the room around it.
    static let barRoom: CGFloat = 4 + 58 + margin

    private let model: ViewerModel
    private let loader: PictureLoader
    private let pictures: any PictureSource
    private let pager: UIPageViewController
    private lazy var top = UIHostingController(rootView: ViewerTopBar(model: model) { [weak self] in self?.close() })
    private lazy var bottom = UIHostingController(rootView: ViewerBottomBar(model: model))
    private var isTurning = false
    private var wasRefreshing = false

    init(model: ViewerModel, loader: PictureLoader, pictures: any PictureSource) {
        self.model = model
        self.loader = loader
        self.pictures = pictures
        pager = UIPageViewController(transitionStyle: .scroll, navigationOrientation: .horizontal, options: [.interPageSpacing: 16])
        super.init(nibName: nil, bundle: nil)
        modalPresentationStyle = .fullScreen
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) { fatalError("made in code only") }

    /// Lets the viewer grow out of the picture of its photo in `grid`, and go back to that of the one shown last.
    func grow(from grid: PhotoGridController) {
        let options = UIViewController.Transition.ZoomOptions()
        options.alignmentRectProvider = { [weak self] _ in
            guard let self, let page else { return nil }
            view.layoutIfNeeded()
            return page.place(in: view)
        }
        options.interactiveDismissShouldBegin = { [weak self] context in
            // Sideways leads to the next photo, and an enlarged one is moved about.
            context.willBegin && self?.model.framer == nil && self?.page?.isEnlarged != true
                && context.velocity.dy > abs(context.velocity.dx)
        }
        preferredTransition = .zoom(options: options) { [weak self, weak grid] _ in
            self.flatMap { grid?.picture(of: $0.model.photo.key) }
        }
    }

    private var page: PhotoPage? { pager.viewControllers?.first as? PhotoPage }

    override var prefersStatusBarHidden: Bool { !model.showsBars }
    override var prefersHomeIndicatorAutoHidden: Bool { !model.showsBars }
    override var preferredStatusBarUpdateAnimation: UIStatusBarAnimation { .fade }

    override func viewDidLoad() {
        super.viewDidLoad()
        view.backgroundColor = UIColor(Palette.page)
        pager.dataSource = self
        pager.delegate = self
        add(pager)
        pager.view.frame = view.bounds
        pager.view.autoresizingMask = [.flexibleWidth, .flexibleHeight]
        pager.setViewControllers([page(for: model.photo)], direction: .forward, animated: false)

        for bar in [top, bottom] as [UIViewController] {
            add(bar)
            bar.view.backgroundColor = .clear
            bar.view.translatesAutoresizingMaskIntoConstraints = false
            let width = bar.view.widthAnchor.constraint(equalTo: view.safeAreaLayoutGuide.widthAnchor, constant: -2 * Self.margin)
            width.priority = .defaultHigh
            NSLayoutConstraint.activate([
                bar.view.centerXAnchor.constraint(equalTo: view.safeAreaLayoutGuide.centerXAnchor),
                bar.view.widthAnchor.constraint(lessThanOrEqualToConstant: Self.barWidth),
                width,
            ])
        }
        top.sizingOptions = .intrinsicContentSize
        top.safeAreaRegions = []
        bottom.sizingOptions = .intrinsicContentSize
        bottom.safeAreaRegions = []
        NSLayoutConstraint.activate([
            top.view.topAnchor.constraint(equalTo: view.safeAreaLayoutGuide.topAnchor, constant: 4),
            bottom.view.bottomAnchor.constraint(equalTo: view.safeAreaLayoutGuide.bottomAnchor, constant: -4),
        ])
        wasRefreshing = model.session.library.isRefreshing
    }

    override func viewDidAppear(_ animated: Bool) {
        super.viewDidAppear(animated)
        // Coming back from a dismissal that was let go of, it still plays.
        if model.playback == nil { model.begin() }
    }

    override func viewDidDisappear(_ animated: Bool) {
        super.viewDidDisappear(animated)
        if isBeingDismissed { model.stop() }
    }

    private func add(_ child: UIViewController) {
        addChild(child)
        view.addSubview(child.view)
        child.didMove(toParent: self)
    }

    /// Runs again whenever something it read of the model or the library is another.
    override func updateProperties() {
        super.updateProperties()
        let library = model.session.library
        let (timeline, isRefreshing) = (model.photos.timeline ?? Timeline(), library.isRefreshing)
        showBars(model.showsBars)
        let (shown, playback) = (model.photo, model.playback)
        if model.isOver { return close() }
        // Pages change hands then; it is asked again after that.
        guard !isTurning else { return }
        if model.follow(timeline) {
            // The pager keeps the pages beside this one, which may be others now.
            pager.dataSource = nil
        }
        // While a frame is put, no finger leads to another photo.
        let source = model.framer == nil ? self : nil
        if pager.dataSource !== source { pager.dataSource = source }
        if page?.photo.key != shown.key, model.photo.key == shown.key {
            pager.setViewControllers([page(for: shown)], direction: .forward, animated: !UIAccessibility.isReduceMotionEnabled)
        }
        page?.show(shown)
        page?.playback = playback
        page?.framer = model.framer
        model.spot = page?.spot
        if wasRefreshing, !isRefreshing { page?.retry() }
        wasRefreshing = isRefreshing
        let isPreview = page?.isPreview == true
        if model.isPreview != isPreview { model.isPreview = isPreview }
    }

    private func showBars(_ isShown: Bool) {
        guard top.view.isUserInteractionEnabled != isShown else { return }
        for bar in [top, bottom] as [UIViewController] {
            bar.view.isUserInteractionEnabled = isShown
            bar.view.accessibilityElementsHidden = !isShown
        }
        UIView.animate(withDuration: 0.25) { [self] in
            for bar in [top, bottom] as [UIViewController] { bar.view.alpha = isShown ? 1 : 0 }
            setNeedsStatusBarAppearanceUpdate()
            setNeedsUpdateOfHomeIndicatorAutoHidden()
        }
    }

    private func page(for photo: Photo) -> PhotoPage {
        let page = PhotoPage(photo: photo, thumbnail: loader[photo.key], pictures: pictures)
        page.onPreview = { [weak self] in self?.setNeedsUpdateProperties() }
        page.onTap = { [weak self] in self?.model.showsBars.toggle() }
        page.onHold = { [weak self] isHeld in
            guard let self, model.photo.isLive else { return }
            if isHeld { model.playMotion() } else { model.stop() }
        }
        let overlay = UIHostingController(rootView: PhotoOverlay(model: model, photo: photo, spot: page.spot))
        overlay.safeAreaRegions = []
        page.cover(with: overlay)
        return page
    }

    private func close() {
        // Asked itself, it would only close a sheet over it.
        if !isBeingDismissed { presentingViewController?.dismiss(animated: true) }
    }

    override func accessibilityPerformEscape() -> Bool {
        escaped()
        return true
    }

    override var keyCommands: [UIKeyCommand]? {
        [
            UIKeyCommand(input: UIKeyCommand.inputEscape, modifierFlags: [], action: #selector(escaped)),
            UIKeyCommand(input: UIKeyCommand.inputLeftArrow, modifierFlags: [], action: #selector(wentBack)),
            UIKeyCommand(input: UIKeyCommand.inputRightArrow, modifierFlags: [], action: #selector(wentOn)),
        ]
    }

    @objc private func escaped() { if model.framer == nil { close() } else { model.endFraming() } }
    @objc private func wentBack() { turn(by: -1) }
    @objc private func wentOn() { turn(by: 1) }

    private func turn(by step: Int) {
        guard !isTurning, model.framer == nil, let next = model.neighbor(of: model.photo.key, by: step) else { return }
        pager.setViewControllers([page(for: next)], direction: step > 0 ? .forward : .reverse, animated: false)
        model.turn(to: next)
    }
}

extension PhotoViewer: UIPageViewControllerDataSource, UIPageViewControllerDelegate {
    func pageViewController(_ pager: UIPageViewController, viewControllerBefore page: UIViewController) -> UIViewController? {
        neighbor(of: page, by: -1)
    }

    func pageViewController(_ pager: UIPageViewController, viewControllerAfter page: UIViewController) -> UIViewController? {
        neighbor(of: page, by: 1)
    }

    private func neighbor(of page: UIViewController, by step: Int) -> UIViewController? {
        (page as? PhotoPage).flatMap { model.neighbor(of: $0.photo.key, by: step) }.map(page(for:))
    }

    func pageViewController(_ pager: UIPageViewController, willTransitionTo pages: [UIViewController]) { isTurning = true }

    func pageViewController(
        _ pager: UIPageViewController,
        didFinishAnimating finished: Bool,
        previousViewControllers: [UIViewController],
        transitionCompleted completed: Bool
    ) {
        isTurning = false
        for case let page as PhotoPage in previousViewControllers where completed { page.playback = nil }
        if completed, let page { model.turn(to: page.photo) }
        setNeedsUpdateProperties()
    }
}

extension PhotoGridController {
    /// Shows a photo of the grid over the whole screen, and those around it in `photos`.
    func open(_ key: Int64, of photos: any PhotoSet, session: Session) {
        guard let pictures = try? session.pictures, let model = ViewerModel(key: key, of: photos, session: session) else { return }
        let viewer = PhotoViewer(model: model, loader: loader, pictures: pictures)
        viewer.grow(from: self)
        present(viewer, animated: true)
    }
}
