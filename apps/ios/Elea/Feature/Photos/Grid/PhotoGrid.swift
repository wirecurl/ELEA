import EleaEngine
import SwiftUI

/// The photos of a timeline by month, under a header that scrolls away with them.
struct PhotoGrid<Header: View>: UIViewControllerRepresentable {
    let timeline: Timeline
    let loader: PictureLoader
    let selection: Selection
    /// Changes when the person asks for the open tab again, which leads back to the top.
    let returns: Int
    /// What covers the photos beside the edges of the screen: the bars at the top and at the bottom.
    let bars: PhotoGridBars
    @Binding var isHeaderGone: Bool
    let onOpen: (Int64, PhotoGridController) -> Void
    let onRefresh: () -> Void
    /// The photos up to this place are on the screen or were.
    var onReach: (Int) -> Void = { _ in }
    @ViewBuilder let header: Header

    func makeUIViewController(context: Context) -> PhotoGridController {
        context.coordinator.returns = returns
        return PhotoGridController(loader: loader)
    }

    func updateUIViewController(_ grid: PhotoGridController, context: Context) {
        grid.onHeader = { isHeaderGone = $0 }
        grid.onOpen = { [weak grid] key in if let grid { onOpen(key, grid) } }
        grid.onRefresh = onRefresh
        grid.onReach = onReach
        grid.bars = bars
        grid.isStill = context.environment.accessibilityReduceMotion
        grid.onPick = { selection.begin() }
        grid.onChoose = { selection.keys = $0 }
        grid.show(timeline, header: AnyView(header))
        grid.select(selection.keys, isSelecting: selection.isActive)
        if context.coordinator.returns != returns {
            context.coordinator.returns = returns
            grid.returnToTop()
        }
    }

    func makeCoordinator() -> Coordinator { Coordinator() }

    final class Coordinator {
        var returns = 0
    }
}

struct PhotoGridBars: Equatable {
    var top: CGFloat = 0
    var bottom: CGFloat = 0
}

final class PhotoGridController: UIViewController {
    var onHeader: (Bool) -> Void = { _ in }
    var onOpen: (Int64) -> Void = { _ in }
    /// The person begins to pick photos.
    var onPick: () -> Void = {}
    /// These are the ones picked now.
    var onChoose: (Set<Int64>) -> Void = { _ in }
    var onRefresh: () -> Void = {}
    var onReach: (Int) -> Void = { _ in }
    var bars = PhotoGridBars() { didSet { if bars != oldValue { view.setNeedsLayout() } } }
    /// Whether the person asked for less motion.
    var isStill = false

    private(set) var timeline = Timeline()
    let loader: PictureLoader
    private let header = UIHostingController(rootView: AnyView(EmptyView()))
    private let scrubber = Scrubber()
    private let shade = StatusShade()
    private let feedback = UISelectionFeedbackGenerator()
    /// Nil until the width is known, which decides what to begin with.
    private var level: Int?
    /// What the layout in use was made for.
    private var laidOut: (metrics: GridMetrics, header: CGFloat)?
    private var isZooming = false
    private var isHeaderGone = false
    /// How far the photos on the screen go.
    private var reached = 0
    private var chosen: Set<Int64> = []
    private(set) lazy var sweeper = Sweeper(over: photos)
    private var sweep: Sweep?
    private var pace = Pace()

    private lazy var photos = UICollectionView(frame: .zero, collectionViewLayout: emptyLayout)
    private lazy var emptyLayout: TimelineLayout = {
        let metrics = GridMetrics(width: 1, columns: 1)
        return TimelineLayout(grid: GridLayout(months: [], ratio: { _ in 1 }, metrics: metrics), months: [])
    }()

    private var layout: TimelineLayout? { photos.collectionViewLayout as? TimelineLayout }

    init(loader: PictureLoader) {
        self.loader = loader
        super.init(nibName: nil, bundle: nil)
        loader.onArrival = { [weak self] in self?.showPicture(of: $0) }
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) { fatalError("made in code only") }

    override func viewDidLoad() {
        super.viewDidLoad()
        photos.backgroundColor = UIColor(Palette.page)
        photos.dataSource = self
        photos.delegate = self
        // The loader knows better what is wanted next.
        photos.isPrefetchingEnabled = false
        photos.contentInsetAdjustmentBehavior = .never
        photos.showsVerticalScrollIndicator = false
        photos.alwaysBounceVertical = true
        photos.keyboardDismissMode = .onDrag
        // The shade does that, all the way under a bar.
        photos.topEdgeEffect.isHidden = true
        photos.register(PhotoCell.self, forCellWithReuseIdentifier: PhotoCell.identifier)
        let heading = UICollectionView.elementKindSectionHeader
        photos.register(MonthHeading.self, forSupplementaryViewOfKind: heading, withReuseIdentifier: MonthHeading.identifier)
        photos.allowsMultipleSelectionDuringEditing = true
        photos.addGestureRecognizer(UIPinchGestureRecognizer(target: self, action: #selector(pinched)))
        photos.addGestureRecognizer(UILongPressGestureRecognizer(target: self, action: #selector(held)))
        sweeper.onBegin = { [weak self] in self?.beginSweep(at: $0) }
        sweeper.onReach = { [weak self] in self?.sweep(to: $0) }
        sweeper.onEnd = { [weak self] in
            self?.sweep = nil
            self?.rest()
        }
        let refresh = UIRefreshControl()
        refresh.addAction(
            UIAction { [weak self, weak refresh] _ in
                self?.onRefresh()
                // How far it is stands in the header.
                refresh?.endRefreshing()
            },
            for: .valueChanged
        )
        photos.refreshControl = refresh
        view.addSubview(photos)

        addChild(header)
        header.view.backgroundColor = .clear
        header.safeAreaRegions = []
        photos.addSubview(header.view)
        header.didMove(toParent: self)

        view.addSubview(shade)
        scrubber.onDrag = { [weak self] in self?.scroll(to: $0) }
        scrubber.onRelease = { [weak self] in self?.rest() }
        view.addSubview(scrubber)
        registerForTraitChanges([UITraitPreferredContentSizeCategory.self]) { (self: Self, _) in self.view.setNeedsLayout() }
    }

    func show(_ timeline: Timeline, header: AnyView) {
        self.header.rootView = header
        loadViewIfNeeded()
        view.setNeedsLayout()
        guard timeline != self.timeline else { return }
        let old = self.timeline
        self.timeline = timeline
        guard laidOut != nil else { return }
        if timeline.hasPlaces(of: old) {
            for cell in photos.visibleCells { refresh(cell) }
        } else {
            lay(anchor: anchorAfterChange(from: old), animated: false)
        }
        wantPictures()
    }

    /// Shows the photos of `keys` as picked, and has a tap pick others while `isSelecting`.
    func select(_ keys: Set<Int64>, isSelecting: Bool) {
        if photos.isEditing != isSelecting { photos.isEditing = isSelecting }
        sweeper.isEnabled = isSelecting
        if !isSelecting { sweeper.end() }
        chosen = keys
        showChosen()
    }

    private func showChosen() {
        guard let layout else { return }
        let shown = Set(photos.indexPathsForSelectedItems ?? [])
        let wanted = Set(chosen.compactMap(timeline.index).map(layout.path))
        for path in shown.subtracting(wanted) { photos.deselectItem(at: path, animated: false) }
        for path in wanted.subtracting(shown) { photos.selectItem(at: path, animated: false, scrollPosition: []) }
    }

    @objc private func held(_ gesture: UILongPressGestureRecognizer) {
        if gesture.state == .began {
            guard !photos.isEditing, photos.indexPathForItem(at: gesture.location(in: photos)) != nil else { return }
            photos.isEditing = true
            onPick()
        }
        sweeper.follow(gesture)
    }

    private func beginSweep(at path: IndexPath) {
        sweep = Sweep(start: key(at: path), before: chosen)
        sweep(to: path)
    }

    private func sweep(to path: IndexPath) {
        guard let picked = sweep?.picked(to: key(at: path), in: timeline), picked != chosen else { return }
        feedback.selectionChanged()
        chosen = picked
        showChosen()
        onChoose(picked)
    }

    private func key(at path: IndexPath) -> Int64 { timeline.photos[timeline.months[path.section].photos.lowerBound + path.item].key }

    func returnToTop() {
        photos.setContentOffset(CGPoint(x: -photos.contentInset.left, y: -photos.contentInset.top), animated: !isStill)
    }

    /// The view that shows a photo, scrolled to if need be; nil once the photo is gone.
    func picture(of key: Int64) -> UIView? {
        guard let index = timeline.index(of: key), let layout else { return nil }
        let path = layout.path(of: index)
        let frame = layout.grid.frames[index]
        let shown = photos.bounds.inset(by: photos.contentInset)
        if frame.minY < shown.minY || frame.maxY > shown.maxY {
            photos.scrollToItem(at: path, at: .centeredVertically, animated: false)
            photos.layoutIfNeeded()
        }
        return (photos.cellForItem(at: path) as? PhotoCell)?.picture
    }

    override func viewDidLayoutSubviews() {
        super.viewDidLayoutSubviews()
        var safe = view.window?.safeAreaInsets ?? view.safeAreaInsets
        // A sheet begins below the status bar.
        safe.top = max(0, safe.top - view.convert(view.bounds, to: nil).minY)
        safe.top += bars.top
        safe.bottom += bars.bottom
        photos.frame = view.bounds
        photos.contentInset = UIEdgeInsets(
            top: safe.top,
            left: safe.left,
            bottom: safe.bottom + 12,
            right: safe.right
        )
        let width = view.bounds.width - safe.left - safe.right
        guard width > 0 else { return }
        let height = header.sizeThatFits(in: CGSize(width: width, height: .greatestFiniteMagnitude)).height
        header.view.frame = CGRect(x: 0, y: 0, width: width, height: height)
        let level = min(level ?? GridLevel.standard(width: width), GridLevel.count(width: width) - 1)
        self.level = level
        let metrics = metrics(at: level, width: width)
        if laidOut?.metrics != metrics || laidOut?.header != height {
            // What stood at the top stands there still, unless that is the header.
            lay(anchor: isHeaderGone ? anchor(at: CGPoint(x: width / 2, y: safe.top + 1)) : nil, animated: false)
        }
        shade.frame = CGRect(x: 0, y: 0, width: view.bounds.width, height: safe.top + 12)
        lookForHeader()
        scrubber.track = safe.top + 60...max(safe.top + 60, view.bounds.height - photos.contentInset.bottom - 30)
        scrubber.center.x = view.bounds.width - safe.right - Scrubber.size.width / 2
        wantPictures()
    }

    private func metrics(at level: Int, width: CGFloat) -> GridMetrics {
        GridMetrics(
            width: width,
            columns: GridLevel.columns[level],
            textScale: MonthHeading.scale(for: traitCollection),
            hasMonths: timeline.hasMonths
        )
    }

    /// Lays the photos out anew for what is known now, with the photo of `anchor` where that says.
    private func lay(anchor: (photo: Int, y: CGFloat)?, animated: Bool, completion: @escaping () -> Void = {}) {
        guard let level else { return }
        let metrics = metrics(at: level, width: header.view.bounds.width)
        let top = header.view.bounds.height
        let months = timeline.months.map(\.photos)
        let grid = GridLayout(months: months, ratio: { [timeline] in CGFloat(timeline.photos[$0].ratio) }, metrics: metrics, top: top)
        let layout = TimelineLayout(grid: grid, months: months, anchor: anchor)
        laidOut = (metrics, top)
        if animated {
            photos.setCollectionViewLayout(layout, animated: true) { _ in completion() }
            return
        }
        photos.collectionViewLayout = layout
        photos.reloadData()
        if anchor != nil { photos.contentOffset = layout.targetContentOffset(forProposedContentOffset: photos.contentOffset) }
        showChosen()
        photos.layoutIfNeeded()
        completion()
    }

    /// The photo at a point of the window and how far down it stands.
    private func anchor(at point: CGPoint) -> (photo: Int, y: CGFloat)? {
        guard let grid = layout?.grid else { return nil }
        let inContent = CGPoint(x: point.x, y: point.y + photos.contentOffset.y)
        return grid.photo(near: inContent).map { ($0, grid.frames[$0].midY - photos.contentOffset.y) }
    }

    /// The first photo on the screen that is still there, so that nothing jumps when others come or go above it.
    private func anchorAfterChange(from old: Timeline) -> (photo: Int, y: CGFloat)? {
        guard isHeaderGone, let grid = layout?.grid, grid.frames.count == old.photos.count else { return nil }
        let top = photos.contentOffset.y
        for index in grid.photos(from: top + photos.contentInset.top, to: top + photos.bounds.height) {
            if let now = timeline.index(of: old.photos[index].key) { return (now, grid.frames[index].midY - top) }
        }
        return nil
    }

    @objc private func pinched(_ gesture: UIPinchGestureRecognizer) {
        if gesture.state == .began { feedback.prepare() }
        guard gesture.state == .changed, !isZooming, let level else { return }
        let step = gesture.scale > 1.3 ? -1 : gesture.scale < 0.77 ? 1 : 0
        guard step != 0 else { return }
        gesture.scale = 1
        let next = level + step
        guard (0..<GridLevel.count(width: header.view.bounds.width)).contains(next) else { return }
        self.level = next
        isZooming = true
        feedback.selectionChanged()
        lay(anchor: anchor(at: gesture.location(in: view)), animated: !isStill) { [weak self] in
            self?.isZooming = false
            self?.lookForHeader()
            self?.wantPictures()
        }
        wantPictures()
    }

    private func scroll(to progress: CGFloat) {
        let top = -photos.contentInset.top
        photos.setContentOffset(CGPoint(x: photos.contentOffset.x, y: top + progress * range), animated: false)
    }

    /// How far the photos can scroll.
    private var range: CGFloat {
        max(0, photos.contentSize.height + photos.contentInset.top + photos.contentInset.bottom - photos.bounds.height)
    }

    private func wantPictures() {
        guard let grid = layout?.grid, !timeline.isEmpty else { return }
        let (top, height) = (photos.contentOffset.y, photos.bounds.height)
        let shown = grid.photos(from: top, to: top + height)
        let around = grid.photos(from: top - height / 2, to: top + 1.5 * height)
        let wanted = Array(shown) + (shown.upperBound..<around.upperBound) + (around.lowerBound..<shown.lowerBound).reversed()
        if shown.upperBound != reached {
            reached = shown.upperBound
            // Not while SwiftUI is at its layout, which this may be part of.
            Task { onReach(reached) }
        }
        let pixels = grid.metrics.cell * traitCollection.displayScale
        loader.want(wanted.lazy.map { [timeline] in timeline.photos[$0] }, size: pixels <= 64 ? .tiny : .tile, fetches: !pace.isFar)
    }

    private func showPicture(of key: Int64) {
        guard let index = timeline.index(of: key), let path = layout?.path(of: index) else { return }
        (photos.cellForItem(at: path) as? PhotoCell)?.picture.image = loader[key]
    }

    private func refresh(_ cell: UICollectionViewCell) {
        guard let cell = cell as? PhotoCell, let key = cell.key, let index = timeline.index(of: key) else { return }
        cell.show(timeline.photos[index], image: loader[key])
    }

    private func name(of month: Int) -> String { timeline.months[month].start.formatted(.clock.month(.wide).year()) }
}

extension PhotoGridController: UICollectionViewDataSource, UICollectionViewDelegate {
    func numberOfSections(in collectionView: UICollectionView) -> Int { timeline.months.count }

    func collectionView(_ collectionView: UICollectionView, numberOfItemsInSection section: Int) -> Int {
        timeline.months[section].photos.count
    }

    func collectionView(_ collectionView: UICollectionView, cellForItemAt path: IndexPath) -> UICollectionViewCell {
        let cell = collectionView.dequeueReusableCell(withReuseIdentifier: PhotoCell.identifier, for: path)
        let photo = timeline.photos[timeline.months[path.section].photos.lowerBound + path.item]
        (cell as? PhotoCell)?.show(photo, image: loader[photo.key])
        return cell
    }

    func collectionView(
        _ collectionView: UICollectionView,
        viewForSupplementaryElementOfKind kind: String,
        at path: IndexPath
    ) -> UICollectionReusableView {
        let view = collectionView.dequeueReusableSupplementaryView(ofKind: kind, withReuseIdentifier: MonthHeading.identifier, for: path)
        (view as? MonthHeading)?.show(name(of: path.section))
        return view
    }

    func collectionView(_ collectionView: UICollectionView, didSelectItemAt path: IndexPath) {
        let key = key(at: path)
        guard !collectionView.isEditing else {
            chosen.insert(key)
            return onChoose(chosen)
        }
        collectionView.deselectItem(at: path, animated: false)
        onOpen(key)
    }

    func collectionView(_ collectionView: UICollectionView, didDeselectItemAt path: IndexPath) {
        chosen.remove(key(at: path))
        onChoose(chosen)
    }

    func scrollViewDidScroll(_ scrollView: UIScrollView) {
        let offset = scrollView.contentOffset.y
        pace.move(to: offset, height: scrollView.bounds.height, at: CACurrentMediaTime())
        lookForHeader()
        wantPictures()
        guard range > scrollView.bounds.height, !timeline.isEmpty,
            scrollView.isTracking || scrollView.isDecelerating || scrubber.isDragging,
            let grid = layout?.grid
        else { return }
        let top = offset + scrollView.contentInset.top
        let month = timeline.hasMonths ? name(of: grid.month(at: top + grid.metrics.headingHeight)) : nil
        scrubber.follow(top / range, month: month)
    }

    func scrollViewDidEndDecelerating(_ scrollView: UIScrollView) { rest() }
    func scrollViewDidEndDragging(_ scrollView: UIScrollView, willDecelerate: Bool) { if !willDecelerate { rest() } }
    func scrollViewDidEndScrollingAnimation(_ scrollView: UIScrollView) { rest() }

    private func lookForHeader() {
        guard laidOut != nil else { return }
        let isGone = photos.contentOffset.y + photos.contentInset.top > header.view.bounds.height - 12
        guard isGone != isHeaderGone else { return }
        isHeaderGone = isGone
        UIView.animate(withDuration: 0.25) { self.shade.alpha = isGone ? 1 : 0 }
        // Not while SwiftUI is at its layout, which this may be part of.
        Task { onHeader(isHeaderGone) }
    }

    /// The photos stand still, so what was passed over for speed is wanted now.
    private func rest() {
        pace = Pace()
        wantPictures()
    }
}

/// Keeps the clock and what else stands in the bars at the top readable over photos.
private final class StatusShade: UIView {
    /// Over this height at its end it fades.
    private static let fade: CGFloat = 36

    override class var layerClass: AnyClass { CAGradientLayer.self }

    init() {
        super.init(frame: .zero)
        alpha = 0
        isUserInteractionEnabled = false
        color()
        registerForTraitChanges([UITraitUserInterfaceStyle.self]) { (self: Self, _) in self.color() }
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) { fatalError("made in code only") }

    override func layoutSubviews() {
        super.layoutSubviews()
        let end = max(0, 1 - Self.fade / max(bounds.height, 1))
        (layer as? CAGradientLayer)?.locations = [0, end, 1].map { NSNumber(value: $0) }
    }

    private func color() {
        let page = UIColor(Palette.page).resolvedColor(with: traitCollection)
        (layer as? CAGradientLayer)?.colors = [0.85, 0.7, 0].map { page.withAlphaComponent($0).cgColor }
    }
}

/// Tells scrolling far from looking at photos one after the other.
nonisolated struct Pace {
    /// So many windows a second.
    private static let far: CGFloat = 2.5
    /// Single steps of a finger say little, as two may come right after each other.
    private static let moment = 0.1

    private(set) var isFar = false
    private var from: CGFloat?
    private var since: TimeInterval = 0

    mutating func move(to offset: CGFloat, height: CGFloat, at time: TimeInterval) {
        guard let from else {
            (self.from, since) = (offset, time)
            return
        }
        let passed = time - since
        guard passed >= Self.moment else { return }
        isFar = abs(offset - from) / passed > Self.far * height
        (self.from, since) = (offset, time)
    }
}
