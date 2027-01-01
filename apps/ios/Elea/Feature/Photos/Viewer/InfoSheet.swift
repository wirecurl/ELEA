import EleaEngine
import SwiftUI

/// What is known of a photo: at once what the timeline has, and the rest from the server.
struct InfoSheet: View {
    let model: ViewerModel

    @State private var details: PhotoDetails?
    @State private var problem: Problem?
    @State private var dealings: PeopleDealings
    @State private var shownPerson: String?
    @Environment(\.dismiss) private var dismiss

    init(model: ViewerModel) {
        self.model = model
        _dealings = State(initialValue: PeopleDealings(session: model.session))
    }

    private var photo: Photo { model.photo }

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 16) {
                Text(.info)
                    .type(.titleLarge)
                    .foregroundStyle(Palette.text)
                    .padding(.horizontal, Metrics.titleMargin - Metrics.pageMargin)
                    .accessibilityAddTraits(.isHeader)
                if let description = details?.description, !description.isEmpty {
                    Segments { RowText(icon: .lucideText, title: Text(verbatim: description)).cardRow() }
                }
                if let faces = model.faces {
                    PeopleInPhoto(
                        faces: faces,
                        isShared: photo.isShared,
                        dealings: dealings,
                        onShow: { shownPerson = $0 },
                        onPoint: { face in leave { model.point(at: face) } },
                        onFrame: model.canFrame ? { face in leave { model.frame(face) } } : nil
                    )
                }
                Segments { rows }
                if let problem {
                    ProblemText(problem.message)
                } else if details == nil {
                    ProgressView().frame(maxWidth: .infinity)
                }
            }
            .padding(.horizontal, Metrics.pageMargin)
            .padding(.vertical, 24)
        }
        .background(Palette.page)
        .presentationDetents([.medium, .large])
        .presentationDragIndicator(.visible)
        .overlay(alignment: .bottom) { NoticePill(notices: model.session.notices).padding(.bottom, 12) }
        .personSheet($shownPerson, session: model.session)
        .peopleQuestions(dealings)
        .task(id: photo.key) {
            (details, problem) = (nil, nil)
            model.wantFaces()
            await model.session.people.want()
            do throws(Problem) {
                let details = try await model.session.details(of: photo.key, in: model.photos.album)
                self.details = details
                model.faces?.take(details)
            } catch {
                problem = error
            }
        }
    }

    /// Goes back to the photo for what is done there.
    private func leave(for action: () -> Void) {
        dismiss()
        action()
    }

    @ViewBuilder
    private var rows: some View {
        let taken = Date(clock: photo.taken)
        FactRow(
            icon: .lucideCalendar,
            title: Text(taken, format: .clock.day().month(.wide).year()),
            detail: Text(taken, format: .clock.weekday(.wide).hour().minute())
        )
        if let place = details?.place {
            RowText(icon: .lucideMapPin, title: Text(verbatim: place.name()), detail: place.surroundings().map(Text.init(verbatim:)))
                .cardRow()
                .accessibilityElement(children: .combine)
        }
        if let details {
            if let camera = details.camera ?? details.lens {
                let lens = details.camera == nil ? nil : details.lens
                RowText(icon: .lucideAperture, title: Text(verbatim: camera), detail: lens.map(Text.init(verbatim:)))
                    .cardRow()
                    .accessibilityElement(children: .combine)
            }
            let measures = Text(verbatim: details.measures(of: photo))
            RowText(
                icon: .lucideFile,
                title: details.fileName.map(Text.init(verbatim:)) ?? measures,
                detail: details.fileName == nil ? nil : measures
            )
            .cardRow()
            .accessibilityElement(children: .combine)
        }
        if let adder = details?.addedToAlbumBy {
            RowText(icon: .lucideSquareLibrary, title: Text(.album), detail: Text(.addedBy(adder)))
                .cardRow()
                .accessibilityElement(children: .combine)
        }
        if photo.isShared {
            RowText(icon: .lucideUsers, title: Text(.sharedLibrary), detail: details?.contributor.map { Text(.addedBy($0)) })
                .cardRow()
                .accessibilityElement(children: .combine)
        }
    }
}

extension PhotoPlace {
    func name(in locale: Locale = .current) -> String { locale.isGerman ? germanCity ?? city : city }

    /// Its region, unless that is called as the place is, and its country.
    func surroundings(in locale: Locale = .current) -> String? {
        let region = locale.isGerman ? germanRegion ?? region : region
        let country = country.flatMap { locale.localizedString(forRegionCode: $0) ?? $0 }
        let parts = [region == name(in: locale) ? nil : region, country].compactMap(\.self)
        return parts.isEmpty ? nil : parts.joined(separator: ", ")
    }
}

private extension Locale {
    var isGerman: Bool { language.languageCode == .german }
}

extension PhotoDetails {
    /// How large it is, and how long.
    func measures(of photo: Photo) -> String {
        var parts: [String] = []
        if let width, let height { parts.append("\(width) × \(height)") }
        if photo.isVideo { parts.append(photo.length) }
        if let size = fileSize.flatMap(Int64.init(exactly:)) { parts.append(size.formatted(.byteCount(style: .file))) }
        return parts.joined(separator: " · ")
    }
}
