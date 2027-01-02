import EleaEngine
import SwiftUI

/// That something is looked for in the photo, or why nothing came of it.
struct SearchNote: View {
    let search: MaskSearch

    var body: some View {
        if let wanted = search.wanted {
            let told = wanted.sought.searching
            FloatingCard {
                ProgressView().accessibilityHidden(true)
                VStack(alignment: .leading, spacing: 2) {
                    Text(told).type(.bodyMedium).foregroundStyle(Palette.text)
                    Text(.editSubjectSearchingAbout).type(.bodySmall).foregroundStyle(Palette.secondaryText)
                }
                .accessibilityElement(children: .combine)
            } actions: {
                FloatingAction(name: .cancel) { search.drop() }.accessibilityLabel(Text(wanted.sought.cancel))
            }
            .onAppear { AccessibilityNotification.Announcement(String(localized: told)).post() }
        } else if let notice = search.notice {
            FloatingCard {
                Text(notice.told).type(.bodyMedium).foregroundStyle(Palette.text)
            } actions: {
                HStack(spacing: 12) {
                    if notice.canPass { FloatingAction(name: .retry, action: search.retry) }
                    IconAction(icon: .lucideX, name: .close, action: search.hush).padding(.vertical, -8).padding(.trailing, -10)
                }
            }
            .onAppear { AccessibilityNotification.Announcement(String(localized: notice.told)).post() }
        }
    }
}

extension Sought {
    static let all = [Self.subject, .sky]

    /// As a mask, and all but that.
    var new: (itself: NewMask, around: NewMask) {
        switch self {
        case .subject: (.subject, .background)
        case .sky: (.sky, .aroundSky)
        }
    }

    /// What to do about it where the server does not find any.
    var off: LocalizedStringResource {
        switch self {
        case .subject: .editSubjectOff
        case .sky: .editSkyOff
        }
    }

    fileprivate var searching: LocalizedStringResource {
        switch self {
        case .subject: .editSubjectSearching
        case .sky: .editSkySearching
        }
    }

    fileprivate var cancel: LocalizedStringResource {
        switch self {
        case .subject: .editSubjectCancel
        case .sky: .editSkyCancel
        }
    }
}

extension NewMask {
    nonisolated var kind: MaskKind {
        switch self {
        case .gradient: .gradient
        case .circle: .circle
        case .subject: .subject
        case .background: .background
        case .sky: .sky
        case .aroundSky: .aroundSky
        }
    }
}

extension MaskSearch.Notice {
    /// Whether asking again may change it.
    var canPass: Bool {
        switch self {
        case .none, .full, .failed(.turnedOff, _), .failed(.noMemory, _): false
        case .failed: true
        }
    }

    var told: LocalizedStringResource {
        switch self {
        case .full(let limit): limit.told
        case .none(let wanted): wanted.sought == .sky ? .editSkyNone : .editSubjectNone
        case .failed(let problem, let wanted): Self.told(problem, isOfSky: wanted.sought == .sky)
        }
    }

    private static func told(_ problem: SearchProblem, isOfSky: Bool) -> LocalizedStringResource {
        switch problem {
        case .turnedOff: isOfSky ? .editSkyDisabled : .editSubjectDisabled
        case .noModel: isOfSky ? .editSkyNoModel : .editSubjectNoModel
        case .busy: isOfSky ? .editSkyBusy : .editSubjectBusy
        case .noMemory: isOfSky ? .editSkyNoMemory : .editSubjectNoMemory
        case .originalsAway: .problemOriginalsAway
        case .offline: .editSubjectOffline
        case .failed: isOfSky ? .editSkyFailed : .editSubjectFailed
        }
    }
}
