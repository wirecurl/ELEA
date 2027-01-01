import EleaEngine
import SwiftUI

/// Asks which stars and keywords the photos should have.
struct LabelsSheet: View {
    let session: Session
    let onChoose: (LabelFilter) -> Void

    @State private var filter: LabelFilter
    @State private var keywords: [String]?
    @State private var sought = ""
    @State private var problem: Problem?
    @Environment(\.dismiss) private var dismiss

    init(session: Session, filter: LabelFilter, onChoose: @escaping (LabelFilter) -> Void) {
        self.session = session
        self.onChoose = onChoose
        _filter = State(initialValue: filter)
    }

    var body: some View {
        SheetPage(title: .searchLabels) {
            SheetText(.searchStars)
            stars
            Divider()
            if let keywords {
                // One that no photo has any more could not be taken out.
                let all = filter.keywords.filter { !keywords.contains($0) } + keywords
                SheetText(all.isEmpty ? .searchKeywordsNone : isFull ? .searchKeywordsMost(SearchFilters.mostKeywords) : .searchKeywords)
                if filter.keywords.count > 1 { match }
                ChoiceField(label: .searchKeywordsFind, count: all.count, text: $sought)
                let matching = all.filter { sought.isFound(in: $0) }
                LazySegments(items: matching, id: \.self) { keyword in
                    let isChosen = filter.keywords.contains(keyword)
                    CheckRow(title: Text(verbatim: keyword), isChosen: isChosen) {
                        if isChosen { filter.keywords.removeAll { $0 == keyword } } else { filter.keywords.append(keyword) }
                    }
                    .disabled(isFull && !isChosen)
                }
                if matching.isEmpty, !all.isEmpty { SheetText(.searchKeywordsNotFound) }
            }
            if let problem { ProblemText(problem.message) }
        } footer: {
            ActionButton(title: .searchShow) {
                onChoose(filter)
                dismiss()
            }
        }
        .task {
            do throws(Problem) { keywords = try await session.keywords() } catch { problem = error }
        }
    }

    private var isFull: Bool { filter.keywords.count >= SearchFilters.mostKeywords }

    private var stars: some View {
        ViewThatFits(in: .horizontal) {
            HStack(spacing: 8) {
                starPicker
                Spacer(minLength: 0)
                unrated
            }
            VStack(alignment: .leading, spacing: 8) {
                starPicker
                unrated.padding(.horizontal, Metrics.titleMargin - Metrics.pageMargin)
            }
        }
        .sensoryFeedback(.selection, trigger: filter.stars)
    }

    /// A tap on what is chosen leaves any.
    private var starPicker: some View {
        HStack(spacing: 0) {
            ForEach(UInt8(1)...5, id: \.self) { count in
                let isSet = count <= filter.stars ?? 0
                Button {
                    filter.stars = filter.stars == count ? nil : count
                    filter.isUnrated = false
                } label: {
                    Lucide(isSet ? .lucideStarFilled : .lucideStar)
                        .foregroundStyle(isSet ? Palette.accent : Palette.secondaryText)
                        .padding(4)
                        .frame(minWidth: 44, minHeight: 44)
                        .contentShape(.rect)
                }
                .buttonStyle(.plain)
                .accessibilityLabel(Text(.searchStarsFrom(Int(count))))
                .accessibilityAddTraits(filter.stars == count ? .isSelected : [])
            }
        }
    }

    private var unrated: some View {
        Chip(icon: nil, text: Text(.searchUnrated), isSet: filter.isUnrated) {
            filter.isUnrated.toggle()
            filter.stars = nil
        }
        .fixedSize()
    }

    private var match: some View {
        HStack(spacing: 8) {
            Chip(icon: nil, text: Text(.searchKeywordsAll), isSet: !filter.isAnyKeyword) { filter.isAnyKeyword = false }
            Chip(icon: nil, text: Text(.searchKeywordsAny), isSet: filter.isAnyKeyword) { filter.isAnyKeyword = true }
        }
        .padding(.horizontal, Metrics.titleMargin - Metrics.pageMargin)
        .accessibilityElement(children: .contain)
        .accessibilityLabel(Text(.searchKeywordsMatch))
    }
}
