import EleaEngine
import Observation

/// Which photo the viewer shows, what of it plays, and what is done to it.
@Observable
final class ViewerModel {
    private(set) var photo: Photo
    private(set) var playback: Playback?
    /// There is no address to play from.
    private var lacksVideo = false
    var showsBars = true
    /// The picture is not the one for a whole screen, which cannot be had.
    var isPreview = false
    /// Why the last change was not made.
    private(set) var problem: Problem?
    /// Who is who shows on the photos, until the viewer closes.
    private(set) var showsNames = false
    /// The one face that is shown while the others are not, by its id.
    private(set) var pointed: String?
    /// The frame that is put around somebody now.
    private(set) var framer: Framer?
    /// The faces in the photo shown, once somebody wanted them.
    private(set) var faces: OpenFaces?
    /// Whose photos show over this one.
    var shownPerson: String?
    /// Nothing is left to show.
    private(set) var isOver = false
    /// The photo does not show as its file is.
    private(set) var isEdited = false

    @ObservationIgnored let session: Session
    @ObservationIgnored let dealings: PeopleDealings
    /// Where the photo shown is on its page.
    @ObservationIgnored var spot: PhotoSpot?
    /// Those it is one of.
    @ObservationIgnored let photos: any PhotoSet
    @ObservationIgnored private var timeline: Timeline
    @ObservationIgnored private var loading: Task<Void, Never>?
    /// As it was left at the last video.
    @ObservationIgnored private var isMuted = true

    /// Nil without a photo of this key.
    init?(key: Int64, of photos: any PhotoSet, session: Session) {
        guard let timeline = photos.timeline, let index = timeline.index(of: key) else { return nil }
        self.session = session
        dealings = PeopleDealings(session: session)
        self.photos = photos
        self.timeline = timeline
        photo = timeline.photos[index]
    }

    /// Whether what moves cannot be shown.
    var failsToPlay: Bool { lacksVideo || playback?.phase == .failed }

    /// The photo so many places after the one with this key.
    func neighbor(of key: Int64, by step: Int) -> Photo? {
        guard let index = timeline.index(of: key), timeline.photos.indices.contains(index + step) else { return nil }
        return timeline.photos[index + step]
    }

    func turn(to photo: Photo) {
        guard photo.key != self.photo.key else { return }
        self.photo = photo
        problem = nil
        (faces, pointed, framer) = (nil, nil, nil)
        if showsNames { wantFaces() }
        begin()
    }

    /// Stays with the photo shown for as long as `timeline` has it, and goes on to the next one that is left after that.
    /// Returns whether anything changed.
    func follow(_ timeline: Timeline) -> Bool {
        guard timeline != self.timeline else { return false }
        let old = self.timeline
        self.timeline = timeline
        if let index = timeline.index(of: photo.key) {
            let isOther = timeline.photos[index].version != photo.version
            if photo != timeline.photos[index] { photo = timeline.photos[index] }
            if isOther, photo.isVideo { begin() }
        } else if let next = Self.next(after: photo.key, from: old, in: timeline) {
            turn(to: next)
        } else {
            stop()
            isOver = true
        }
        return true
    }

    private static func next(after key: Int64, from old: Timeline, in timeline: Timeline) -> Photo? {
        guard let place = old.index(of: key) else { return nil }
        let isLeft = { (photo: Photo) in timeline.index(of: photo.key) != nil }
        let left = old.photos[place...].first(where: isLeft) ?? old.photos[..<place].last(where: isLeft)
        return left.flatMap { timeline.index(of: $0.key) }.map { timeline.photos[$0] }
    }

    /// What an album alone shows has people only for whose photo it is, and a video has them nowhere in particular.
    var canShowNames: Bool { !photo.isVideo && !photo.isAlbumOnly }
    var showsFaces: Bool { showsBars && canShowNames && playback == nil && (showsNames || pointed != nil) }
    /// Frames can be put on the photo and moved.
    var canFrame: Bool { canShowNames && faces?.found?.takesFrames == true }

    func wantFaces() {
        if faces == nil, !photo.isAlbumOnly { faces = try? session.people.faces(in: photo.key) }
    }

    func toggleNames() {
        showsNames = !showsNames && pointed == nil
        pointed = nil
        if showsNames { wantFaces() }
    }

    /// Shows where a face is.
    func point(at face: PhotoFace) {
        showsBars = true
        pointed = face.id
    }

    /// Has the user frame somebody to add, or a face anew.
    func frame(_ face: PhotoFace?) {
        guard canFrame, let found = faces?.found, let spot else { return }
        stop()
        showsBars = true
        framer = Framer(face: face, in: found, spot: spot)
    }

    func endFraming() { framer = nil }

    /// Keeps a frame that was moved, or asks who is in one that is new.
    func submitFrame() {
        guard let framer, let frame = framer.frame else { return }
        if let face = framer.face {
            dealings.act { () throws(Problem) in
                try await self.session.move(face.id, to: frame, geometry: framer.geometry)
                self.endFraming()
            }
        } else {
            dealings.ask(.framed(NewFace(key: photo.key, frame: frame, geometry: framer.geometry, isShared: photo.isShared)))
        }
    }

    /// Plays the photo shown if it is a video.
    func begin() {
        stop()
        if photo.isVideo { load(motion: false) }
    }

    /// Plays the motion of a Live Photo once.
    func playMotion() {
        stop()
        if photo.isLive { load(motion: true) }
    }

    func stop() {
        loading?.cancel()
        playback?.stop()
        playback = nil
        lacksVideo = false
    }

    func mute(_ isMuted: Bool) {
        self.isMuted = isMuted
        playback?.isMuted = isMuted
    }

    private func load(motion: Bool) {
        loading = Task { [weak self, session, key = photo.key] in
            let address = try? await session.videoAddress(of: key, motion: motion)
            guard !Task.isCancelled, let self else { return }
            guard let address else {
                lacksVideo = true
                return
            }
            let playback = Playback(address: address, isMuted: motion || isMuted)
            if motion { playback.onEnd = { [weak self] in self?.stop() } }
            self.playback = playback
            playback.play()
        }
    }

    func toggleFavorite() async {
        let photo = photo
        await change { () throws(Problem) in try await self.session.setFavorite([photo.key], !photo.isFavorite) }
    }

    /// The viewer goes on to the next photo once the timeline says that this one is gone.
    func trash() async {
        let key = photo.key
        await change { () throws(Problem) in try await self.session.trash([key]) }
    }

    /// There is nothing to edit of what an album alone shows, and a video is not edited here.
    var canEdit: Bool { !photo.isVideo && !photo.isAlbumOnly }

    func readEdit() async {
        let key = photo.key
        let status = try? await session.editStatus(of: key)
        if key == photo.key { isEdited = status.map { $0 != EditStatus.none } ?? false }
    }

    /// The album the photo is shown in, if any.
    var album: Album? { photos.album.flatMap { session.albums.state[$0] } }

    /// The person whose photos these are, if they are somebody's.
    var person: Person? { photos.person.flatMap { session.people.state[$0] } }

    func removeFromAlbum() async {
        guard let album = photos.album else { return }
        let key = photo.key
        await change { () throws(Problem) in try await self.session.remove([key], from: album) }
    }

    /// Has the album shown by this photo, or by the one the server picks if it is this one already.
    func toggleCover() async {
        guard let album else { return }
        let key = isCover ? nil : photo.key
        await change { () throws(Problem) in try await self.session.setCover(of: album.id, to: key) }
    }

    /// Its owner chose the photo to show the album by.
    var isCover: Bool { album.map { $0.isCoverChosen && $0.cover == photo.key } ?? false }

    private func change(_ change: () async throws(Problem) -> Void) async {
        do throws(Problem) {
            try await change()
            problem = nil
        } catch {
            problem = error
        }
    }
}
