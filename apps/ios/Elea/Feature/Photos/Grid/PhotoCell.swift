import EleaEngine
import SwiftUI
import UIKit

/// A photo in the grid: its picture, and small marks where there is room for them.
final class PhotoCell: UICollectionViewCell {
    static let identifier = "photo"
    /// Photos at least this wide carry marks.
    private static let marked: CGFloat = 56

    private(set) var key: Int64?
    let picture = UIImageView()
    private lazy var marks = PhotoMarks(in: contentView, over: picture)
    private var photo: Photo?
    private var badge: UIView?

    override var isSelected: Bool { didSet { if isSelected != oldValue { showChoice() } } }

    override init(frame: CGRect) {
        super.init(frame: frame)
        picture.contentMode = .scaleAspectFill
        picture.clipsToBounds = true
        contentView.addSubview(picture)
        isAccessibilityElement = true
        accessibilityTraits = [.image, .button]
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) { fatalError("made in code only") }

    func show(_ photo: Photo, image: UIImage?) {
        key = photo.key
        self.photo = photo
        picture.backgroundColor = UIColor(hex: photo.color)
        picture.image = image
        showMarks()
    }

    override func layoutSubviews() {
        super.layoutSubviews()
        placePicture()
        showMarks()
    }

    private func placePicture() {
        let inset = isSelected ? min(bounds.width, bounds.height) * 0.08 : 0
        picture.frame = contentView.bounds.insetBy(dx: inset, dy: inset)
        picture.layer.cornerRadius = inset
        badge?.frame.origin = CGPoint(x: inset + 4, y: inset + 4)
    }

    private func showChoice() {
        badge?.removeFromSuperview()
        badge = isSelected ? ChosenBadge(width: min(24, bounds.width * 0.4)) : nil
        if let badge { contentView.addSubview(badge) }
        UIView.animate(withDuration: UIAccessibility.isReduceMotionEnabled ? 0 : 0.15) {
            self.placePicture()
            self.contentView.layoutIfNeeded()
        }
    }

    private func showMarks() {
        if bounds.width >= Self.marked, let photo { marks.show(photo) } else if key != nil, marksExist { marks.hide() }
    }

    /// Dense levels never make the views for them.
    private var marksExist: Bool { contentView.subviews.count > (badge == nil ? 1 : 2) }

    override var accessibilityLabel: String? {
        get { photo?.spoken }
        set {}
    }
}

/// Says that a photo is picked.
private final class ChosenBadge: UIView {
    init(width: CGFloat) {
        super.init(frame: CGRect(x: 0, y: 0, width: width, height: width))
        backgroundColor = UIColor(Palette.accent)
        layer.cornerRadius = width / 2
        layer.borderWidth = 1.5
        layer.borderColor = UIColor.white.cgColor
        let check = UIImageView(image: UIImage(resource: .lucideCheck))
        check.tintColor = UIColor(Palette.onAccent)
        check.frame = bounds.insetBy(dx: width * 0.2, dy: width * 0.2)
        addSubview(check)
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) { fatalError("made in code only") }
}

/// What a photo is beside its picture, in its corners.
private final class PhotoMarks {
    private let heart = PhotoMarks.icon(.lucideHeartFilled)
    private let live = PhotoMarks.icon(.lucideCircleDotDashed)
    private let shared = PhotoMarks.icon(.lucideUsers)
    private let stack = PhotoMarks.icon(.lucideLayers2)
    private let duration = PhotoMarks.label()
    private let count = PhotoMarks.label()
    private let rows: [UIStackView]

    init(in view: UIView, over picture: UIView) {
        let top = UIStackView(arrangedSubviews: [shared, stack, count])
        let left = UIStackView(arrangedSubviews: [heart])
        let right = UIStackView(arrangedSubviews: [live, duration])
        rows = [top, left, right]
        for row in rows {
            row.spacing = 3
            row.alignment = .center
            row.translatesAutoresizingMaskIntoConstraints = false
            // What stands out from any photo.
            row.layer.shadowColor = UIColor.black.cgColor
            row.layer.shadowOpacity = 0.6
            row.layer.shadowRadius = 2
            row.layer.shadowOffset = .zero
            view.addSubview(row)
        }
        NSLayoutConstraint.activate([
            top.topAnchor.constraint(equalTo: picture.topAnchor, constant: 5),
            top.trailingAnchor.constraint(equalTo: picture.trailingAnchor, constant: -5),
            left.bottomAnchor.constraint(equalTo: picture.bottomAnchor, constant: -5),
            left.leadingAnchor.constraint(equalTo: picture.leadingAnchor, constant: 5),
            right.bottomAnchor.constraint(equalTo: picture.bottomAnchor, constant: -5),
            right.trailingAnchor.constraint(equalTo: picture.trailingAnchor, constant: -5),
        ])
    }

    func show(_ photo: Photo) {
        heart.isHidden = !photo.isFavorite
        live.isHidden = !photo.isLive
        shared.isHidden = !photo.isShared
        stack.isHidden = photo.stack < 2
        count.isHidden = photo.stack < 2
        count.text = photo.stack.formatted()
        duration.isHidden = !photo.isVideo
        duration.text = photo.length
        for row in rows { row.isHidden = false }
    }

    func hide() { for row in rows { row.isHidden = true } }

    private static func icon(_ icon: ImageResource) -> UIImageView {
        let view = UIImageView(image: UIImage(resource: icon))
        view.tintColor = .white
        view.widthAnchor.constraint(equalToConstant: 15).isActive = true
        view.heightAnchor.constraint(equalToConstant: 15).isActive = true
        return view
    }

    private static func label() -> UILabel {
        let label = UILabel()
        label.font = UIFont(name: TypeStyle.Weight.semibold.fontName, size: 12)
        label.textColor = .white
        return label
    }
}

extension Photo {
    /// How long a video is, as `1:05`.
    var length: String { Duration.milliseconds(durationMs).asLength }

    /// What it is and when it was taken, for VoiceOver.
    var spoken: String {
        let kind: LocalizedStringResource = isVideo ? .video : isLive ? .livePhoto : .photo
        var parts = [String(localized: kind), Date(clock: taken).formatted(.clock.day().month(.wide).year().hour().minute())]
        if isVideo { parts.append(length) }
        if isFavorite { parts.append(String(localized: .favorite)) }
        if isShared { parts.append(String(localized: .inSharedLibrary)) }
        if stack > 1 { parts.append(String(localized: .photosInStack(Int(stack)))) }
        return parts.joined(separator: ", ")
    }
}

nonisolated extension FormatStyle where Self == Date.FormatStyle {
    /// For what a clock showed somewhere; see `Calendar.clock`.
    static var clock: Date.FormatStyle { Date.FormatStyle(calendar: .clock, timeZone: .gmt) }
}

nonisolated extension Duration {
    /// As `1:05`.
    var asLength: String { formatted(.time(pattern: self < .seconds(3600) ? .minuteSecond : .hourMinuteSecond)) }
}
