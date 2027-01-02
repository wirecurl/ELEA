import EleaEngine
import SwiftUI

/// Shows over the photo who can be chosen for a mask, each with their letter.
struct PersonStage: View {
    let choice: PersonChoice
    /// Of the photo on the stage.
    let place: CGRect

    /// How much of the colour of a mask those have who cannot be chosen.
    private static let faint = 0.3

    var body: some View {
        Canvas { context, _ in
            for person in choice.persons {
                guard let area = choice.areas[person.id] else { continue }
                var image = context.resolve(Image(decorative: area, scale: 1).renderingMode(.template))
                image.shading = .color(Palette.masked.opacity(person.isFree ? 1 : Self.faint))
                context.draw(image, in: place)
            }
        }
        .overlay {
            ForEach(choice.persons) { person in
                if let middle = person.state.middle {
                    PersonLetter(letter: person.letter)
                        .position(x: place.minX + middle.x * place.width, y: place.minY + middle.y * place.height)
                }
            }
        }
        .clipped()
        .allowsHitTesting(false)
        .accessibilityHidden(true)
    }
}

/// What a person is called while one of them is chosen. VoiceOver has it from the name of their cut-out.
private struct PersonLetter: View {
    let letter: String
    var isSmall = false

    var body: some View {
        Text(verbatim: letter)
            .type(isSmall ? .bodySmall : .labelLarge, weight: .medium)
            .dynamicTypeSize(.large)
            .foregroundStyle(Palette.mark)
            .frame(width: isSmall ? 18 : 24, height: isSmall ? 18 : 24)
            .background(Palette.markEdge, in: .circle)
            .accessibilityHidden(true)
    }
}

/// In place of the controls of the masks: a cut-out of each person, and what to know before one is chosen.
struct PersonControls: View {
    let search: MaskSearch
    let choice: PersonChoice
    let place: ControlPlace

    @Environment(\.dynamicTypeSize) private var textSize

    var body: some View { controls.task(id: choice.changes) { await choice.follow() } }

    @ViewBuilder private var controls: some View {
        switch place {
        case .below, .low:
            VStack(spacing: 4) {
                heading
                ScrollView(.horizontal) { HStack(spacing: 0) { cuts }.padding(.horizontal, Metrics.titleMargin - 4) }
                    .scrollIndicators(.hidden)
                if choice.limit != nil || (place == .below && !textSize.isAccessibilitySize) { limit }
            }
            .padding(.vertical, 4)
            // The photo needs room as well, as one can choose there.
            .dynamicTypeSize(...(.accessibility3))
        case .beside, .narrow:
            ScrollView {
                VStack(spacing: 4) {
                    heading
                    let width = PersonChoice.cut.width + 8
                    LazyVGrid(columns: [GridItem(.adaptive(minimum: width, maximum: width), spacing: 0)], alignment: .leading, spacing: 0) {
                        cuts
                    }
                    .padding(.horizontal, Metrics.titleMargin - 4)
                    limit
                }
                .padding(.vertical, 8)
            }
        }
    }

    private var heading: some View {
        let asked: LocalizedStringResource = choice.wanted.isAround ? .editPersonsLeave : .editPersonsChoose
        return HStack(spacing: 4) {
            Text(asked)
                .type(.bodyMedium)
                .foregroundStyle(Palette.text)
                .fixedSize(horizontal: false, vertical: true)
                .frame(maxWidth: .infinity, alignment: .leading)
            IconAction(icon: .lucideX, name: .editPersonsStop) { search.drop() }
        }
        .padding(.leading, Metrics.titleMargin)
        .padding(.trailing, 8)
        .onAppear { AccessibilityNotification.Announcement(String(localized: asked)).post() }
    }

    private var cuts: some View {
        ForEach(choice.persons) { person in
            Button {
                search.choose(person)
            } label: {
                CutOut(picture: choice.pictures[person.id], letter: person.letter)
            }
            .buttonStyle(PressedTileStyle())
            .disabled(!person.isFree)
            .opacity(person.isFree ? 1 : 0.4)
            .accessibilityLabel(Text(.editPersonsName(person.letter, String(localized: person.state.side.name))))
        }
    }

    private var limit: some View {
        Text(choice.told)
            .type(.bodySmall)
            .foregroundStyle(Palette.secondaryText)
            .fixedSize(horizontal: false, vertical: true)
            .frame(maxWidth: .infinity, alignment: .leading)
            .padding(.horizontal, Metrics.titleMargin)
    }
}

extension PersonChoice {
    /// What to know before one is chosen.
    var told: LocalizedStringResource {
        switch limit {
        case nil: .editPersonsLimit
        // Who has a mask can still have another.
        case .subjects: .editPersonsFull
        case .some(let limit): limit.told
        }
    }
}

struct CutOut: View {
    let picture: UIImage?
    let letter: String
    var isSmall = false

    var body: some View {
        let size = isSmall ? Improvements.cut : PersonChoice.cut
        return Color.clear
            .frame(width: size.width, height: size.height)
            .background(Palette.inactive)
            .overlay { if let picture { Image(uiImage: picture).resizable().scaledToFit() } }
            .clipShape(.rect(cornerRadius: 10, style: .continuous))
            .overlay(alignment: .bottomLeading) { PersonLetter(letter: letter, isSmall: isSmall).padding(isSmall ? 1 : 3) }
            .padding(4)
            .contentShape(.rect)
    }
}

extension PersonSide {
    var name: LocalizedStringResource {
        switch self {
        case .left: .editPersonsLeft
        case .middle: .editPersonsMiddle
        case .right: .editPersonsRight
        }
    }
}
