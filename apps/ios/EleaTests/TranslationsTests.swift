import Foundation
import Testing

/// Reads the String Catalogs themselves: compiled, a missing German text falls back to English without a word.
struct TranslationsTests {
    @Test(arguments: ["en", "de"])
    func everyTextIsWritten(language: String) throws {
        let strings = try catalog()
        #expect(!strings.isEmpty)
        for (key, entry) in strings {
            let texts = texts(of: entry, in: language)
            #expect(!texts.isEmpty, "\(key) has no \(language) text")
            for text in texts {
                #expect(text.isFinal, "\(key) is not translated to \(language)")
            }
        }
    }

    @Test func pluralsHaveBothForms() throws {
        for (key, entry) in try catalog() {
            for language in ["en", "de"] {
                guard let variations = localization(of: entry, in: language)?["variations"] as? [String: Any] else { continue }
                let plural = variations["plural"] as? [String: Any]
                #expect(plural?["one"] != nil && plural?["other"] != nil, "\(key) lacks a plural form in \(language)")
            }
        }
    }

    @Test func placeholdersAreTheSameInBothLanguages() throws {
        for (key, entry) in try catalog() {
            let english = Set(texts(of: entry, in: "en").map(\.placeholders))
            let german = Set(texts(of: entry, in: "de").map(\.placeholders))
            #expect(english == german, "\(key) has other placeholders in German")
        }
    }

    private struct Text {
        let value: String
        let state: String

        var isFinal: Bool { state == "translated" && !value.isEmpty }
        /// Numbered ones may stand in any order, which is what they are numbered for.
        var placeholders: [String] {
            let all = value.matches(of: /%[0-9$]*(?:@|lld)/).map { String($0.output) }
            return all.allSatisfy { $0.contains("$") } ? all.sorted() : all
        }
    }

    private func catalog() throws -> [String: [String: Any]] {
        let resources = URL(filePath: #filePath).deletingLastPathComponent().appending(path: "../Elea/Resources")
        return try ["Localizable", "InfoPlist"].reduce(into: [:]) { all, name in
            let file = resources.appending(path: name + ".xcstrings")
            let json = try #require(JSONSerialization.jsonObject(with: Data(contentsOf: file)) as? [String: Any])
            all.merge(try #require(json["strings"] as? [String: [String: Any]])) { $1 }
        }
    }

    private func localization(of entry: [String: Any], in language: String) -> [String: Any]? {
        (entry["localizations"] as? [String: [String: Any]])?[language]
    }

    private func texts(of entry: [String: Any], in language: String) -> [Text] {
        units(in: localization(of: entry, in: language) ?? [:])
    }

    /// The texts of a localization, however deep its plural and device forms are nested.
    private func units(in node: [String: Any]) -> [Text] {
        node.flatMap { key, value -> [Text] in
            guard let child = value as? [String: Any] else { return [] }
            if key == "stringUnit" {
                return [Text(value: child["value"] as? String ?? "", state: child["state"] as? String ?? "")]
            }
            return units(in: child)
        }
    }
}
