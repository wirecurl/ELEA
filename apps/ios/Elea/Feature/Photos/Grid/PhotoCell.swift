import EleaEngine
import UIKit

/// A photo in the grid: its picture, and small marks where there is room for them.
final class PhotoCell: UICollectionViewCell {
    static let identifier = "photo"
    /// Photos at least this wide carry marks.
    private static let marked: CGFloat = 56

    private(set) var key: Int64?
    let picture = UIImageView()
    private lazy var marks = PhotoMarks(over: contentView)
    private var photo: Photo?

    override init(frame: CGRect) {
        super.init(frame: frame)
        picture.contentMode = .scaleAspectFill
        picture.clipsToBounds = true
        picture.frame = contentView.bounds
        picture.autoresizingMask = [.flexibleWidth, .flexibleHeight]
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
        showMarks()
    }

    private func showMarks() {
        if bounds.width >= Self.marked, let photo { marks.show(photo) } else if key != nil, marksExist { marks.hide() }
    }

    /// Dense levels never make the views for them.
    private var marksExist: Bool { contentView.subviews.count > 1 }

    override var accessibilityLabel: String? {
        get { photo?.spoken }
        set {}
    }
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

    init(over view: UIView) {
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
            top.topAnchor.constraint(equalTo: view.topAnchor, constant: 5),
            top.trailingAnchor.constraint(equalTo: view.trailingAnchor, constant: -5),
            left.bottomAnchor.constraint(equalTo: view.bottomAnchor, constant: -5),
            left.leadingAnchor.constraint(equalTo: view.leadingAnchor, constant: 5),
            right.bottomAnchor.constraint(equalTo: view.bottomAnchor, constant: -5),
            right.trailingAnchor.constraint(equalTo: view.trailingAnchor, constant: -5),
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
