import EleaEngine
import SwiftUI

/// Where a search found the photo in a text, with what it looked for in bold.
struct FoundTexts: View {
    let texts: [FoundText]

    var body: some View {
        if !texts.isEmpty {
            VStack(alignment: .leading, spacing: 4) {
                ForEach(texts, id: \.self) { Text($0.line).type(.bodyMedium).foregroundStyle(Palette.text).lineLimit(2) }
            }
            .padding(.horizontal, 16)
            .padding(.vertical, 10)
            .glassEffect(.regular, in: .rect(cornerRadius: 20))
            .accessibilityElement(children: .combine)
        }
    }
}

extension FoundText {
    /// Stands in the words around the text for that.
    private static let place = "\u{FFFC}"

    /// The text after what it is.
    var line: AttributedString {
        var line = AttributedString(String(localized: words))
        guard let place = line.range(of: Self.place) else { return line }
        let text = parts.reduce(into: AttributedString()) { text, part in
            var piece = AttributedString(part.text)
            if part.isFound { piece.inlinePresentationIntent = .stronglyEmphasized }
            text += piece
        }
        line.replaceSubrange(place, with: text)
        return line
    }

    private var words: LocalizedStringResource {
        switch source {
        case .caption: .searchFoundCaption(Self.place)
        case .fileName: .searchFoundFileName(Self.place)
        case .photo: .searchFoundText(Self.place)
        case .camera: .searchFoundCamera(Self.place)
        case .keyword: .searchFoundKeyword(Self.place)
        }
    }
}
