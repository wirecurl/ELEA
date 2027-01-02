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
    static let all = [Self.subject, .sky, .person]

    /// As a mask, and all but that.
    var kinds: (itself: MaskKind, around: MaskKind) {
        switch self {
        case .subject: (.subject, .background)
        case .sky: (.sky, .aroundSky)
        case .person: (.person, .aroundPerson)
        }
    }

    /// What to do about it where the server does not find any.
    var off: LocalizedStringResource {
        switch self {
        case .subject: .editSubjectOff
        case .sky, .person: .editSkyOff
        }
    }

    var searching: LocalizedStringResource {
        switch self {
        case .subject: .editSubjectSearching
        case .sky: .editSkySearching
        case .person: .editPersonsSearching
        }
    }

    fileprivate var cancel: LocalizedStringResource {
        switch self {
        case .subject: .editSubjectCancel
        case .sky: .editSkyCancel
        case .person: .editPersonsCancel
        }
    }

    var none: LocalizedStringResource {
        switch self {
        case .subject: .editSubjectNone
        case .sky: .editSkyNone
        case .person: .editPersonsNone
        }
    }

    func told(_ problem: SearchProblem) -> LocalizedStringResource {
        switch problem {
        case .turnedOff: either(.editSubjectDisabled, .editSkyDisabled, .editPersonsDisabled)
        case .noModel: either(.editSubjectNoModel, .editSkyNoModel, .editPersonsNoModel)
        case .busy: either(.editSubjectBusy, .editSkyBusy, .editPersonsBusy)
        case .noMemory: either(.editSubjectNoMemory, .editSkyNoMemory, .editPersonsNoMemory)
        case .originalsAway: .problemOriginalsAway
        case .offline: .editSubjectOffline
        case .failed: either(.editSubjectFailed, .editSkyFailed, .editPersonsFailed)
        }
    }

    private func either(
        _ subject: LocalizedStringResource,
        _ sky: LocalizedStringResource,
        _ person: LocalizedStringResource
    ) -> LocalizedStringResource {
        switch self {
        case .subject: subject
        case .sky: sky
        case .person: person
        }
    }
}

extension SearchProblem {
    /// Whether asking again may change it.
    var canPass: Bool { self != .turnedOff && self != .noMemory }
}

extension MaskSearch.Notice {
    /// Whether asking again may change it.
    var canPass: Bool {
        switch self {
        case .none, .alone, .full: false
        case .failed(let problem, _): problem.canPass
        }
    }

    var told: LocalizedStringResource {
        switch self {
        case .full(let limit): limit.told
        case .none(let wanted): wanted.sought.none
        case .alone: .editPersonsOne
        case .failed(let problem, let wanted): wanted.sought.told(problem)
        }
    }
}
