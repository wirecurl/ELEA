pragma ComponentBehavior: Bound
import QtCore
import QtQuick
import QtQuick.Controls.Basic
import QtQuick.Dialogs
import Elea

// A part of the library as one timeline on a ground that takes on the colours of whatever is in
// view. Months are separated by room and a heading, and the header names the month at the top;
// close up, months become mosaics.
LibraryPage {
    id: root

    property alias scope: libraryAssets.scope
    property alias scopeId: libraryAssets.scopeId
    // Shown on the back button; empty for the first page of a section.
    property string backTitle
    // The blurred scene behind the frosted buttons, and what it was captured from.
    required property Item blurSource
    required property Item backdrop
    readonly property color frostTint: Qt.rgba(ground.r, ground.g, ground.b, 0.62)
    // Height of the title at the bottom of a month heading; the room above it separates months.
    readonly property real headingTitleHeight: 70
    readonly property bool headed: timelineView.sections !== Timeline.None && timelineView.columns <= timelineView.sectionsUpTo
    // The month at the top edge, named in the header once its own heading has scrolled beneath it.
    readonly property int topMonth: libraryAssets.count > 0 && root.headed
                                    ? libraryAssets.sectionStart(timelineView.topIndex, Assets.Month) : -1
    readonly property bool monthInHeader: {
        if (topMonth < 0 || period !== TimelinePage.AllPhotos)
            return false
        for (const heading of timelineView.headers) {
            if (heading.index === topMonth)
                return heading.y + timelineView.headerHeight - 16 < Theme.headerHeight + 8
        }
        return true
    }
    // In the viewer the chrome steps aside while the pointer rests.
    property bool chromeVisible: true
    // Nothing is in the way while a frame is drawn around a face.
    readonly property bool controlsShown: chromeVisible && !faceLayer.drawing
    // Whether the keys of the page apply: not while they adjust such a frame, nor under what covers the page.
    readonly property bool takesKeys: root.current && !faceLayer.drawing && !root.covered
    readonly property bool editing: photoEditor.active || trimEditor.active
    readonly property bool showingSlides: slideshow.active
    readonly property bool comparing: comparison.active
    // Whether the editor, a slideshow or a comparison is over all of it.
    readonly property bool covered: root.editing || root.showingSlides || root.comparing
    // The info panel beside the photo; it stays open from one photo to the next.
    property bool infoShown: false

    // Like Apple Photos, the whole library can be browsed by year and by month as well.
    enum Period { Years, Months, AllPhotos }
    property int period: TimelinePage.AllPhotos
    readonly property bool periodsAvailable: root.scope === Assets.Library && root.backTitle === ""
    // The photo whose year or month the cards show, and where all photos open again.
    property int periodFocus: 0

    // The person an Elea library shows the photos of, as in Library.people; null once they are gone and on other pages.
    property var person: null
    readonly property bool ofPerson: root.scope === Assets.Person && Library.backend === Library.Backend.Elea

    // The album of the page, as in Library.albums; null once it is gone or no longer shared, and on other pages.
    property var album: null
    // Why asking the server for what is in the album failed when the page opened; undefined until it answered.
    property var albumProblem
    readonly property bool ofAlbum: root.inAlbum && Library.backend === Library.Backend.Elea
    readonly property bool albumUnread: root.album !== null && !root.album.read
    readonly property bool albumFailed: root.albumUnread && !Library.refreshing
                                        && (root.albumProblem ?? Library.Problem.None) !== Library.Problem.None

    // The trip of the page, as in Library.trips; null once it is gone, and on other pages.
    readonly property var trip: root.scope === Assets.Trip ? Library.trips.find(trip => trip.id === root.scopeId) ?? null : null

    readonly property bool canChange: !Library.readOnly && root.hiddenPane?.busy !== true
    property bool keepsTrash: Library.keepsTrash
    property bool onElea: Library.backend === Library.Backend.Elea
    readonly property bool inTrash: root.scope === Assets.Trash || root.inNotice
    // The trash, narrowed to what one notice names.
    readonly property bool inNotice: root.scope === Assets.Notice
    // What the user hides, which only shows while its area is open.
    readonly property bool inHidden: root.scope === Assets.Hidden
    readonly property HiddenPane hiddenPane: hiddenLoader.item as HiddenPane
    readonly property bool hiddenOpen: root.hiddenPane?.open === true
    onHiddenOpenChanged: {
        if (root.inHidden && !root.hiddenOpen) {
            viewer.close()
            picked.active = false
        }
    }
    // Photos here are only looked at, taken back out or deleted.
    readonly property bool setApart: root.inTrash || root.inHidden
    // Whether what an action applies to is in the trash.
    readonly property bool targetTrashed: root.inTrash || (root.inHidden && (viewer.active ? libraryAssets.isTrashed(viewer.index)
                                                                                         : picked.allTrashed))
    readonly property bool canCopy: Library.makesCopies && !root.setApart
    readonly property bool canMove: Library.hasSharedLibrary && root.canChange && !root.setApart
    readonly property bool canCorrect: correctionActions.offered && !root.setApart
    readonly property bool canRecognise: contentActions.offered && !root.setApart
    readonly property bool canLabel: root.canChange && !root.setApart
    readonly property bool canHide: root.canChange && !root.setApart && Library.backend === Library.Backend.Elea
    // What the photos of the page were recognised as, of Library.Content; undefined where that is nothing to correct.
    readonly property var content: root.canRecognise && root.scope === Assets.Collection ? Library.contentOf(root.scopeId) : undefined
    readonly property bool ofContent: root.content !== undefined
    readonly property bool canEdit: root.canChange && !root.setApart && Library.backend === Library.Backend.Elea
    readonly property bool canEditViewed: root.canEdit && viewer.active && !viewer.video && !viewer.albumOnly
    property bool canTrim: root.canEdit && Library.trimsVideos
    readonly property bool canTrimViewed: root.canTrim && viewer.active && viewer.video && !viewer.albumOnly
    // Whether all an action applies to is in a library of the user: what is not, others show through an album, and it
    // can only be looked at.
    readonly property bool ownsTarget: viewer.active ? !viewer.albumOnly : !(root.inAlbum && picked.anyAlbumOnly)
    readonly property bool inArchive: root.scope === Assets.Archive
    readonly property bool inAlbum: root.scope === Assets.Album
    // A smart album fills itself.
    readonly property bool takesOut: root.inAlbum && root.album?.smart !== true
    // Albums, people and searches show what they hold, whichever library it is in.
    readonly property bool libraryFiltered: [Assets.Library, Assets.Favorites, Assets.Collection, Assets.Place,
                                             Assets.Trip, Assets.Memory, Assets.Archive, Assets.Trash].includes(root.scope)
    // A reload is when these change, so reading the count ties them to it.
    readonly property bool viewedFavorite: viewer.shown.count > 0 && viewer.shown.isFavorite(viewer.shownIndex)
    readonly property string viewedDate: viewedInfo.undated ? qsTr("No capture time")
                                         : viewer.shown.count > 0 ? viewer.shown.longDateText(viewer.shownIndex) : ""
    readonly property string viewedTime: viewer.shown.count > 0 && !viewedInfo.undated ? viewer.shown.timeText(viewer.shownIndex) : ""
    // What the strip at the bottom of the viewer takes, if there is one.
    readonly property real stripRoom: versionStrip.visible ? versionStrip.height + 12 : viewer.member >= 0 ? 76 : 0
    readonly property string viewedPlace: viewer.shown.count > 0 ? viewer.shown.place(viewer.shownIndex) : ""

    signal back()
    // Those of the search whose photos these are.
    signal filtersCleared()
    // As TripActions tells it.
    signal toldOfTrip(string text, var undo)
    // These were taken out of a comparison and are in the trash now.
    signal trashed(var keys)
    // A state of a photo is no version any more; undo is what Library.restoreVersion() takes.
    signal versionDropped(string text, string undo)

    function stepBack(): bool {
        if (root.showingSlides) {
            (slideshow.item as SlideshowView).end()
            return true
        }
        if (root.comparing) {
            comparison.close()
            return true
        }
        if (root.editing) {
            (photoEditor.item as PhotoEditorView).leave()
            return true
        }
        if (faceLayer.drawing) {
            faceLayer.finish()
            return true
        }
        if (viewedVersions.open) {
            viewedVersions.open = false
            return true
        }
        if (viewer.active) {
            viewer.close()
            return true
        }
        if (picked.active) {
            picked.active = false
            return true
        }
        return false
    }

    // What an action applies to, as {keys, picked}: the photo in the viewer, or else what is picked.
    // Untyped: QML has no type for the 64-bit keys, and list<real> drops them.
    function target() {
        return viewer.active ? { keys: [Number(viewer.key)], picked: false }
                             : { keys: picked.keys(), picked: true }
    }

    // A tile stands for its whole stack where that leaves the view: in the archive, the trash or the other library.
    // Favourites, albums, exports and edits take only the photo shown, and in the viewer every action does.
    function whole(target) {
        return viewer.active ? target : { keys: libraryAssets.withStacks(target.keys), picked: target.picked }
    }

    // Picking ends once something is done with the picked photos.
    function finish(target) {
        if (target.picked)
            picked.active = false
    }

    function allFavorite(keys): bool {
        if (keys.length === 0)
            return false
        for (let i = 0; i < keys.length; ++i) {
            if (!libraryAssets.isFavorite(libraryAssets.indexOfKey(keys[i])))
                return false
        }
        return true
    }

    function toggleFavorite(target = root.target()) {
        Library.setFavorite(target.keys, !(viewer.active ? root.viewedFavorite : root.allFavorite(target.keys)))
    }

    // To the trash, or out of it and where the server keeps none for good; asks first.
    function remove(target = root.target()) {
        if (target.keys.length === 0)
            return
        const left = root.inHidden ? root.untrashed(target.keys) : target.keys
        if (root.inTrash || !root.keepsTrash || left.length === 0) {
            deleteDialog.target = target
            deleteDialog.open()
            return
        }
        const keys = root.inHidden ? left : root.whole(target).keys
        trashDialog.target = target
        trashDialog.keys = keys
        trashDialog.stacks = keys.length > target.keys.length
        trashDialog.shared = root.inHidden ? keys.some(key => libraryAssets.isShared(libraryAssets.indexOfKey(key)))
                                           : Library.whereabouts(keys).shared
        trashDialog.open()
    }

    function restore(target = root.target()) {
        if (root.inHidden)
            root.hiddenPane.restore(target.keys)
        else
            Library.restore(target.keys)
        root.finish(target)
    }

    // The hidden ones of these photos that are not in the trash.
    function untrashed(keys) {
        return keys.filter(key => !libraryAssets.isTrashed(libraryAssets.indexOfKey(key)))
    }

    // From the user alone; asks first.
    function hide(target = root.target()) {
        hideDialog.target = target
        hideDialog.keys = root.whole(target).keys
        hideDialog.open()
    }

    function unhide(target = root.target()) {
        root.hiddenPane.unhide(target.keys)
        root.finish(target)
    }

    function toggleArchived(target = root.target()) {
        Library.setArchived(root.whole(target).keys, !root.inArchive)
        root.finish(target)
    }

    function addToAlbum(id: string, target = root.target()) {
        Library.addToAlbum(id, target.keys)
        root.finish(target)
    }

    function removeFromAlbum(target = root.target()) {
        Library.removeFromAlbum(root.scopeId, target.keys)
        root.finish(target)
    }

    // By the server again when the key is negative.
    function setCover(key: real) {
        if (Library.setAlbumCover(root.scopeId, key))
            root.told(key < 0 ? qsTr("The album cover is chosen automatically") : qsTr("Album cover changed"), "")
    }

    function move(shared: bool, target = root.target()) {
        Library.moveToLibrary(root.whole(target).keys, shared)
        root.finish(target)
    }

    // How many of some items only others can edit.
    function othersIn(keys): int {
        return keys.filter(key => libraryAssets.isAlbumOnly(libraryAssets.indexOfKey(key))).length
    }

    // Clockwise by quarters. Picking goes on, as a photo may need another one.
    function turn(quarters: int, target = root.target()) {
        const done = Library.turn(target.keys, quarters)
        if (done === undefined || done.count === 0)
            return
        const others = root.othersIn(target.keys)
        const text = qsTr("Turned %Ln photo(s).", "", done.count)
        root.edited(others > 0 ? text + " " + qsTr("%Ln item(s) from others stayed as they were.", "", others) : text, done.undo)
    }

    // The photos an action on light and colour is for: no videos, and nothing only others can edit.
    function photosOf(target) {
        if (viewer.active)
            return viewer.video || viewer.albumOnly ? [] : target.keys
        return target.keys.filter(key => {
            const index = libraryAssets.indexOfKey(key)
            return !libraryAssets.isVideo(index) && !libraryAssets.isAlbumOnly(index)
        })
    }

    function copyColour(target = root.target()) {
        colourActions.copy(root.photosOf(target))
    }

    // Picking goes on, as after a turn.
    function pasteColour(target = root.target()) {
        colourActions.paste(root.photosOf(target), root.othersIn(target.keys))
    }

    function resetEdit(target = root.target()) {
        const done = Library.resetEdits(target.keys)
        if (done !== undefined && done.count > 0)
            root.edited(qsTr("Back to the original."), done.undo)
    }

    function askLook(target = root.target()) {
        lookActions.ask(target.keys, () => root.finish(target))
    }

    function toggleVersions() {
        viewer.original.peek.end()
        viewedVersions.open = !viewedVersions.open
        if (viewedVersions.open)
            versionStrip.takeFocus()
        else
            timelineView.forceActiveFocus()
    }

    // `name` is that of the version that is looked at.
    function showVersion(name: string) {
        const done = viewer.chooseVersion()
        if (done !== undefined && done.count > 0)
            root.edited(qsTr("“%1” now shows everywhere.").arg(name), done.undo)
    }

    function edit(target = root.target(), history = false) {
        if (target.keys.length !== 1)
            return
        const isVideo = viewer.active ? viewer.video : libraryAssets.isVideo(libraryAssets.indexOfKey(target.keys[0]))
        if (!isVideo)
            photoEditor.open(target.keys[0], history)
        else if (root.canTrim)
            trimEditor.open(target.keys[0], history)
    }

    function untrim(target = root.target()) {
        const done = Library.untrim(target.keys[0])
        if (done !== undefined && done.count > 0)
            root.trimmed(qsTr("All of the video shows again."), done.undo)
    }

    // Of several picked photos only those; else from the one in the viewer, the picked one or the one under the keyboard
    // cursor on, or from the first in view.
    function showSlides(target = root.target()) {
        const cursor = timelineView.selectedIndex
        const cursorInView = cursor >= 0 && timelineView.tileRect(cursor).y < timelineView.height
                             && timelineView.tileRect(cursor).y + timelineView.tileRect(cursor).height > timelineView.topInset
        const from = viewer.active ? viewer.index
                     : target.keys.length > 0 ? libraryAssets.indexOfKey(target.keys[0])
                     : cursorInView ? cursor : timelineView.topIndex
        slideshow.open(from, target.picked && target.keys.length > 1 ? target.keys : [])
    }

    // The photos to compare: of a stack all that are shown, and no videos.
    function comparable(target) {
        const keys = viewer.active ? (viewer.member >= 0 ? viewer.stack.keys : target.keys) : root.whole(target).keys
        return keys.filter(key => !libraryAssets.isVideo(libraryAssets.indexOfKey(key)))
    }

    // Whether it is a single photo that only others around it can be compared with, which the server finds.
    function standsAlone(target): bool {
        const index = libraryAssets.indexOfKey(target.keys[0] ?? -1)
        return target.keys.length === 1 && root.onElea && index >= 0 && !libraryAssets.isVideo(index)
                && !libraryAssets.isAlbumOnly(index) && root.comparable(target).length === 1
    }

    function compare(target = root.target()) {
        if (root.standsAlone(target)) {
            nearbyPhotos.find(target.keys[0])
            return
        }
        const keys = root.comparable(target)
        const tooFew = () => root.told(qsTr("Choose %L1 to %L2 photos to compare.").arg(Comparison.Least).arg(Comparison.Most), "")
        if (keys.length < Comparison.Least) {
            tooFew()
            return
        }
        if (keys.length > Comparison.Most) {
            root.told(qsTr("No more than %L1 photos can be compared at once. These are %L2.").arg(Comparison.Most).arg(keys.length), "")
            return
        }
        const videos = target.keys.filter(key => libraryAssets.isVideo(libraryAssets.indexOfKey(key))).length
        if (videos > 0)
            root.told(qsTr("Only photos are compared: %Ln video(s) are left out.", "", videos), "")
        if (!comparison.open(keys, -1))
            tooFew()
    }

    // Of a stack all photos that are shown, as they were taken together.
    function correctTime(target = root.target()) {
        correctionActions.askTime(root.whole(target).keys, () => root.finish(target))
    }

    function correctLocation(target = root.target()) {
        correctionActions.askLocation(root.whole(target).keys, () => root.finish(target))
    }

    // The photos do not show what the page gathers.
    function denyContent(target = root.target()) {
        if (contentActions.deny(root.whole(target).keys, root.content, root.title))
            root.finish(target)
    }

    function correctContents(target = root.target()) {
        contentActions.ask(target.keys[0], () => root.finish(target))
    }

    function changeLabels(target = root.target()) {
        manyLabelsDialog.target = target
        manyLabelsDialog.active = true;
        (manyLabelsDialog.item as ManyLabelsDialog).ask(target.keys)
    }

    function labelled(count: int, stars: string, undo: string) {
        root.relabelled(qsTr("Changed the stars and keywords of %Ln item(s).", "", count), stars, undo)
    }

    function readPerson() {
        root.person = root.ofPerson ? personActions.people.find(root.scopeId) ?? null : null
        if (root.person !== null)
            root.title = personActions.nameOf(root.person)
    }

    function readAlbum() {
        root.album = root.inAlbum ? Library.albums.find(album => album.id === root.scopeId) ?? null : null
        if (root.album !== null)
            root.title = root.album.name
    }

    // The photos show somebody else than the person of the page.
    function rejectPerson(target = root.target()) {
        if (personActions.rejectPhotos(root.person, root.whole(target).keys))
            root.finish(target)
    }

    function askWhoElse(target = root.target()) {
        personActions.askPhotos(root.person, root.whole(target).keys, () => root.finish(target))
    }

    function exportOriginal(key = Number(viewer.key)) {
        if (viewer.active && !viewer.savable) {
            root.told(Library.describeLive(Library.Problem.DownloadsForbidden), "")
            return
        }
        exportDialog.key = key
        exportDialog.video = viewer.active ? viewer.video : libraryAssets.isVideo(libraryAssets.indexOfKey(key))
        exportDialog.open()
    }

    function makeCopies(target = root.target()) {
        copiesActions.ask(libraryAssets, target.keys, () => root.finish(target))
    }

    function showWholeTrash() {
        root.scope = Assets.Trash
        root.scopeId = ""
    }

    // Searches for the text alone, or has nothing left to search for.
    function clearFilters() {
        root.filtersCleared()
        if (unfiltered.id === "") {
            root.back()
            return
        }
        root.title = unfiltered.title
        root.scopeId = unfiltered.id
    }

    function showPeriod(period, index) {
        if (period === root.period)
            return
        root.periodFocus = index
        root.period = period
        if (period === TimelinePage.AllPhotos)
            // The month starts at the top with its title and without the room above it.
            timelineView.scrollToIndex(index, root.headingTitleHeight)
    }

    timeline: root.period === TimelinePage.AllPhotos ? timelineView : null
    viewing: viewer.active || root.covered
    picking: picked.active
    onPeriodChanged: picked.active = false
    ground: Theme.ground(timelineView.ambientColor)
    onOfPersonChanged: root.readPerson()
    onTripChanged: {
        if (root.trip !== null)
            root.title = root.trip.name
    }
    onScopeIdChanged: {
        root.albumProblem = undefined
        root.readPerson()
        root.readAlbum()
    }
    Component.onCompleted: {
        root.readPerson()
        root.readAlbum()
    }

    // The end of holding the key for the original, which may come up over another window.
    Keys.onReleased: event => {
        if (event.key === Qt.Key_O && !event.isAutoRepeat)
            viewer.original.peek.release()
    }
    Window.onActiveChanged: if (!Window.active) viewer.original.peek.release()

    Connections {
        target: Library
        enabled: root.ofPerson || root.inAlbum
        function onChanged() {
            root.readPerson()
            root.readAlbum()
        }
    }

    PersonActions {
        id: personActions
        onTold: (text, undo) => root.told(text, undo)
        // The page follows its person into whom they became one with.
        onMerged: (id, into) => {
            if (root.ofPerson && root.scopeId === id)
                root.scopeId = into
        }
    }

    AlbumActions {
        id: albumActions
        onTold: text => root.told(text, "")
        onGone: id => {
            if (root.inAlbum && root.scopeId === id)
                root.back()
        }
        onGuestsRequested: root.guestsRequested()
    }

    TripActions {
        id: tripActions
        onTold: (text, undo) => root.toldOfTrip(text, undo)
    }

    CorrectionActions {
        id: correctionActions
        onCorrected: (text, details, undo) => root.corrected(text, details, undo)
    }

    ContentActions {
        id: contentActions
        onCorrected: (text, undo) => root.recognised(text, undo)
    }

    // Made when first asked for, as every timeline has it.
    Loader {
        id: labelsDialog
        active: false
        sourceComponent: LabelsDialog {
            objectName: "labelsDialog"
            info: viewedInfo
        }
    }

    Loader {
        id: manyLabelsDialog
        // What it is asked about, as target() has it.
        property var target: null
        active: false
        sourceComponent: ManyLabelsDialog {
            objectName: "manyLabelsDialog"
            onRelabelled: (count, undo) => {
                root.finish(manyLabelsDialog.target)
                root.labelled(count, "", undo)
            }
        }
    }

    StarKeys {
        active: root.takesKeys && Library.tellsLabels && (viewer.active || picked.count > 0)
        blocked: Library.readOnly ? qsTr("This account is read-only.")
                 : root.targetTrashed ? qsTr("What is in the trash can’t get stars. Restore it first.")
                 : root.inHidden ? qsTr("What is hidden can’t get stars. Show it again first.")
                 : !root.ownsTarget ? qsTr("Only photos and videos in your libraries can get stars.") : ""
        keys: () => root.target().keys
        onTold: text => root.told(text, "")
        onRelabelled: (count, stars, undo) => root.labelled(count, stars, undo)
    }

    Recognition {
        id: recognition
        library: Library
        collection: root.scope === Assets.Collection ? root.scopeId : ""
        active: root.current && root.scope === Assets.Collection
    }

    LookActions {
        id: lookActions
        assets: libraryAssets
        onTold: text => root.told(text, "")
        onEdited: (text, undo) => root.edited(text, undo)
    }

    ColourActions {
        id: colourActions
        copyKey: copyColourKey.nativeText
        pasteKey: pasteColourKey.nativeText
        onTold: text => root.told(text, "")
        onEdited: (text, undo) => root.edited(text, undo)
    }

    Assets {
        id: libraryAssets
        library: Library
        onAlbumRead: problem => {
            root.albumProblem = problem
            // What keeps the whole library from being up to date is told anyway.
            if (problem !== Library.Problem.None && Library.problem === Library.Problem.None && !Library.expired
                    && root.album?.read)
                root.told(qsTr("The album may not be up to date."), "")
        }
    }

    AssetInfo {
        id: viewedInfo
        library: Library
        key: (viewer.active || infoPanel.visible) && viewer.key !== "" && !root.inHidden ? Number(viewer.key) : -1
        album: root.ofAlbum ? root.scopeId : ""
        detailed: infoPanel.visible
    }

    Selection {
        id: picked
        assets: libraryAssets
    }

    ConfirmDialog {
        id: deleteDialog
        objectName: "deleteDialog"
        // Untyped for the same reason as target().
        property var target: ({ keys: [], picked: false })
        title: qsTr("Delete %Ln item(s) permanently?", "", target.keys.length)
        text: root.setApart
              ? qsTr("The item(s) will be removed from the server and from every album. This can’t be undone.", "", target.keys.length)
              : qsTr("This server keeps no trash, so the item(s) will be removed from the server and from every album for good. This can’t be undone.", "", target.keys.length)
        acceptText: qsTr("Delete")
        destructive: true
        onAccepted: {
            if (root.inHidden)
                root.hiddenPane.deletePermanently(target.keys)
            else
                Library.deletePermanently(target.keys)
            root.finish(target)
        }
    }

    TrashDialog {
        id: trashDialog
        objectName: "trashDialog"
        // Untyped for the same reason as target().
        property var target: ({ keys: [], picked: false })
        concealed: root.inHidden
        onAccepted: {
            if (root.inHidden)
                root.hiddenPane.trash(keys)
            else
                Library.trash(keys)
            root.finish(target)
        }
    }

    HideDialog {
        id: hideDialog
        objectName: "hideDialog"
        // Untyped for the same reason as target().
        property var target: ({ keys: [], picked: false })
        onAccepted: root.finish(target)
    }

    ConfirmDialog {
        id: emptyTrashDialog
        title: qsTr("Empty the Trash?")
        text: qsTr("%Ln item(s) will be removed from the server for good. This can’t be undone.", "", libraryAssets.count)
        acceptText: qsTr("Empty Trash")
        destructive: true
        onAccepted: Library.emptyTrash()
    }

    Exporter {
        id: exporter
        library: Library
        onStatusChanged: if (status === Exporter.Status.Done || status === Exporter.Status.Failed) exportNoticeTimer.restart()
    }

    AppSettings {
        id: exportSettings
        category: "export"
        property url folder: StandardPaths.writableLocation(StandardPaths.PicturesLocation)
    }

    FolderDialog {
        id: exportDialog
        property real key: -1
        // Of a trimmed one the part is saved, not the original.
        property bool video: false
        title: video ? qsTr("Export Video") : qsTr("Export Original")
        acceptLabel: qsTr("Export")
        currentFolder: exportSettings.folder
        onAccepted: {
            exportSettings.folder = selectedFolder
            exportNotice.video = video
            exporter.exportOriginal(key, selectedFolder)
        }
    }

    CopiesActions {
        id: copiesActions
        folder: exportSettings.folder
        onFolderChosen: folder => exportSettings.folder = folder
    }

    Timer {
        id: exportNoticeTimer
        interval: 6000
    }

    // Why a search looked at texts alone; empty when it did not.
    readonly property string onlyTextsNote: {
        switch (contentSearch.pictures) {
        case ContentSearch.Pictures.Disabled:
            return qsTr("Only texts, file names and cameras were searched, since smart search is off.")
        case ContentSearch.Pictures.NotReady:
            return qsTr("Only texts, file names and cameras were searched. Smart search is still being set up.")
        case ContentSearch.Pictures.Unavailable:
            return qsTr("Only texts, file names and cameras were searched. Smart search cannot run right now.")
        }
        return ""
    }

    NearbyPhotos {
        id: nearbyPhotos
        library: Library
        onWaiting: root.told(qsTr("Looking for similar photos…"), "")
        onFound: (key, keys) => {
            // The user went on meanwhile.
            if (!root.takesKeys || root.target().keys[0] !== key)
                return
            if (keys.length < Comparison.Least || !comparison.open(keys, key))
                root.told(qsTr("No similar photos were taken around this one."), "")
        }
        onFailed: (problem, details) => root.told(problem === Library.Problem.Other ? details : Library.describeLive(problem), "")
    }

    ContentSearch {
        id: contentSearch
        library: Library
        query: root.scope === Assets.Search ? root.scopeId : ""
        onFound: libraryAssets.reload()
    }
    PhotoQuery {
        id: unfiltered
        text: contentSearch.text
    }

    Item {
        anchors.fill: parent

        Rectangle {
            anchors.fill: parent
            color: root.ground
        }

        SpokenTimeline {
            id: timelineView
            objectName: "timeline"
            anchors.fill: parent
            title: root.title
            describe: index => [libraryAssets.isVideo(index) ? qsTr("Video") : qsTr("Photo"),
                                libraryAssets.durationText(index), libraryAssets.longDateText(index),
                                libraryAssets.timeText(index), libraryAssets.place(index),
                                libraryAssets.isFavorite(index) ? qsTr("Favorite") : ""]
            assets: libraryAssets
            spacing: 2
            zoomLevel: 3
            sections: libraryAssets.chronological ? Timeline.Month : Timeline.None
            sectionsUpTo: 18
            headerHeight: 116
            mosaicUpTo: 8
            markDays: libraryAssets.chronological
            marksShared: !root.libraryFiltered || Library.libraryFilter !== Library.LibraryFilter.Shared
            leftInset: Theme.margin
            rightInset: Theme.margin
            topInset: Theme.headerHeight + (pageNote.text !== "" ? pageNote.height + 12 : 0)
            bottomInset: 220
            selectionColor: Theme.text
            selection: picked
            checkColor: Theme.accent
            // Takes the keys back from the years and months when they close, and from the password when the area opens.
            focus: root.period === TimelinePage.AllPhotos && (!root.inHidden || root.hiddenOpen)
            activeFocusOnTab: true
            enabled: !viewer.active && !root.covered
            // Rendered once into a texture that both the screen and the frosted panels reuse.
            layer.enabled: true
            layer.smooth: true
            onActivated: index => viewer.show(index)
            onMenuRequested: (index, position) => photoMenu.show(index, position)
        }

        Viewer {
            id: viewer
            objectName: "viewer"
            anchors.fill: parent
            timeline: timelineView
            versions: viewedVersions
            enabled: !root.showingSlides && !root.comparing
            covered: Qt.point(editBadge.needed ? editBadge.x + editBadge.width + 8 : 0, editBadge.y + 3)
            rightInset: root.infoShown && viewer.active ? infoPanel.width + 2 * infoPanel.anchors.rightMargin : 0
            onActiveChanged: {
                root.chromeVisible = true
                idle.stop()
            }
            Behavior on rightInset { NumberAnimation { duration: Theme.slow; easing.type: Easing.OutCubic } }
        }
    }

    // On the page itself: whatever has a hover handler on the photo keeps the movement from what lies below it.
    HoverHandler {
        id: movement
        readonly property point spot: movement.point.scenePosition
        enabled: viewer.active
        onSpotChanged: {
            root.chromeVisible = true
            idle.restart()
        }
    }
    Timer {
        id: idle
        interval: 2200
        onTriggered: {
            if (faceLayer.overTag)
                idle.restart()
            else
                root.chromeVisible = false
        }
    }

    PhotoVersions {
        id: viewedVersions
        objectName: "viewedVersions"
        library: Library
        key: root.canEditViewed && viewer.key !== "" ? Number(viewer.key) : -1
    }

    TextLayer {
        id: textLayer
        objectName: "textLayer"
        anchors.fill: parent
        photoViewer: viewer
        find: contentSearch.text
        copyKey: copyTextKey.nativeText
        allKey: allTextKey.nativeText
        onTold: text => root.told(text, "")
    }

    FaceLayer {
        id: faceLayer
        objectName: "faceLayer"
        anchors.fill: parent
        photoViewer: viewer
        info: viewedInfo
        actions: personActions
        blurSource: root.blurSource
        backdrop: root.backdrop
        tint: root.frostTint
        canChange: !root.setApart
        controlsVisible: root.chromeVisible
        topInset: Theme.headerHeight
        // Clear of the photos of a stack.
        bottomInset: root.stripRoom > 0 ? 28 + root.stripRoom : 16
        marked: infoPanel.visible ? infoPanel.markedFace : ""
        held: faceMenu.visible ? faceMenu.face.id : ""
        onDrawingChanged: {
            root.chromeVisible = true
            idle.stop()
        }
        onMenuRequested: (face, tag) => faceMenu.show(face, tag, false)
    }

    FaceMenu {
        id: faceMenu
        objectName: "faceMenu"
        actions: personActions
        canChange: !root.setApart
        shared: visible && Library.whereabouts([viewedInfo.key]).shared
        onPersonRequested: (id, name) => root.opened(Assets.Person, id, name)
        onMoveRequested: face => faceLayer.draw(face)
    }

    FoundNotes {
        anchors.fill: parent
        visible: !viewer.active
        timeline: timelineView
        source: contentSearch
        color: Theme.text
        foundColor: Theme.found
    }

    // On top of what was found or recognised, and scrolling with it.
    AppLabel {
        id: pageNote
        objectName: "pageNote"
        x: Theme.margin
        y: timelineView.tilesTop - (root.headed ? timelineView.headerHeight : 0) - pageNote.height - 12
        width: parent.width - 2 * Theme.margin
        visible: text !== "" && libraryAssets.count > 0 && !viewer.active
        wrapMode: Text.Wrap
        text: root.scope === Assets.Collection ? recognition.notes.join(" ")
              : root.inHidden ? qsTr("This is missing for you everywhere else: in the library, in albums and in search. The page locks when you leave it or do nothing for five minutes.")
              : root.onlyTextsNote
        color: Theme.secondaryText
        font.pixelSize: 14
    }

    // Month headings in the flow of the timeline.
    Repeater {
        id: months
        readonly property var entries: timelineView.headers
        // By number, as every frame of a scroll brings new entries and would make all of these anew.
        model: months.entries.length

        MonthHeading {
            id: heading
            objectName: "monthHeading"
            required property int index
            readonly property var entry: months.entries[heading.index]
            x: Theme.margin
            y: heading.entry?.y ?? 0
            width: root.width - 2 * Theme.margin
            height: timelineView.headerHeight
            visible: !viewer.active
            assets: libraryAssets
            assetIndex: heading.entry?.index ?? -1
        }
    }

    // Above the cards of years and months, which come later.
    HeaderGlass {
        z: 1
        width: parent.width
        height: Theme.headerHeight
        content: root.period === TimelinePage.AllPhotos ? timelineView : periodsPane
        ground: root.ground
        opacity: viewer.active ? 0 : 1
        visible: opacity > 0
        Behavior on opacity { NumberAnimation { duration: Theme.fast } }
    }

    Column {
        anchors.horizontalCenter: parent.horizontalCenter
        y: timelineView.contentBottom + 40
        spacing: 4
        visible: !viewer.active && libraryAssets.count > 0 && root.scope === Assets.Library && y < root.height

        AppLabel {
            anchors.horizontalCenter: parent.horizontalCenter
            readonly property int videos: libraryAssets.videoCount
            readonly property int photos: libraryAssets.count - videos
            text: qsTr("%Ln photo(s)", "", photos) + ", " + qsTr("%Ln video(s)", "", videos)
            color: Theme.text
            font.pixelSize: 15
            font.weight: Font.Bold
        }
        AppLabel {
            anchors.horizontalCenter: parent.horizontalCenter
            text: qsTr("Synced with %1").arg(Library.server.replace(/^https?:\/\//, "").replace(/\/api\/?$/, "").replace(/\/$/, ""))
            color: Theme.secondaryText
            font.pixelSize: 13
        }
    }

    Column {
        anchors.centerIn: parent
        spacing: 10
        visible: libraryAssets.count === 0 && !viewer.active && root.scope !== Assets.Search && (!root.inHidden || root.hiddenOpen)
        width: Math.min(420, parent.width - 2 * Theme.margin)
        // Nothing is said to be empty that may not be.
        readonly property int emptiness: recognition.emptiness

        AppBusyIndicator {
            anchors.horizontalCenter: parent.horizontalCenter
            running: root.ofAlbum ? root.albumUnread && !root.albumFailed
                                  : root.inHidden ? false : Library.refreshing || parent.emptiness === Recognition.Asking
            visible: running
        }
        AppLabel {
            width: parent.width
            horizontalAlignment: Text.AlignHCenter
            visible: text !== ""
            text: root.ofAlbum ? root.album === null ? qsTr("Album not found")
                                 : root.albumFailed ? qsTr("Not loaded yet")
                                 : root.albumUnread ? qsTr("Loading the album")
                                 : root.album.smart ? qsTr("Nothing matches yet") : qsTr("This album is empty")
                  : root.inHidden ? qsTr("Nothing hidden")
                  : Library.refreshing ? qsTr("Loading your library…")
                  : root.scope === Assets.Library ? qsTr("No photos yet")
                  : root.inNotice ? qsTr("None of these are in the trash any more")
                  : root.ofPerson && root.person === null ? qsTr("This person is not here")
                  : root.scope === Assets.Trip ? qsTr("Nothing from this trip")
                  : parent.emptiness === Recognition.Fetching ? qsTr("Not loaded yet")
                  : parent.emptiness === Recognition.Asking ? ""
                  : parent.emptiness === Recognition.SoFar ? qsTr("Nothing found so far")
                  : qsTr("Nothing here")
            color: Theme.text
            font.pixelSize: 20
            font.weight: Font.Bold
        }
        AppLabel {
            width: parent.width
            horizontalAlignment: Text.AlignHCenter
            wrapMode: Text.Wrap
            visible: (root.ofAlbum || root.inHidden || !Library.refreshing) && text !== ""
            text: root.ofAlbum ? root.album === null ? qsTr("It may have been deleted, or is no longer shared with you.")
                                 : root.albumFailed ? qsTr("What is in this album comes from your server, which can’t be reached right now.")
                                 : root.albumUnread ? qsTr("What is in it comes from your server.")
                                 : root.album.smart ? root.album.viewer ? qsTr("Photos and videos appear here by themselves.")
                                                                        : qsTr("Photos and videos that meet the criteria appear here by themselves.")
                                 : root.album.viewer ? qsTr("Photos and videos appear here once somebody adds them.")
                                                     : qsTr("Select photos in the library and add them to this album.")
                  : root.inHidden ? qsTr("To hide photos and videos, select them and choose “Hide” in the menu.")
                  : Library.problem !== Library.Problem.None
                  ? Library.describe(Library.problem)
                  : parent.emptiness === Recognition.Fetching ? qsTr("What belongs here comes from your server.")
                  : parent.emptiness === Recognition.SoFar ? recognition.notes.length > 0 ? recognition.notes.join(" ")
                                                             : Library.describe(Library.Problem.Offline)
                  : root.inNotice ? qsTr("They were restored or deleted permanently.")
                  : root.ofPerson && root.person === null ? qsTr("They were merged with somebody, or no photo shows them any more.")
                  : root.scope === Assets.Trip ? qsTr("There are no photos or videos of it in this library.")
                  : root.ofPerson ? qsTr("Photos in the trash or the archive are not shown here.")
                  : root.scope !== Assets.Library ? ""
                  : Library.backend === Library.Backend.Elea ? qsTr("Photos and videos uploaded to %1 appear here.").arg(Application.displayName)
                  : qsTr("Photos and videos uploaded to Immich appear here.")
            color: Theme.secondaryText
            font.pixelSize: 14
        }
        IconButton {
            anchors.horizontalCenter: parent.horizontalCenter
            height: 36
            visible: root.inNotice && !Library.refreshing
            text: qsTr("Show Whole Trash")
            fill: Theme.control
            onClicked: root.showWholeTrash()
        }
        IconButton {
            anchors.horizontalCenter: parent.horizontalCenter
            height: 36
            visible: root.ofAlbum && root.albumFailed
            text: qsTr("Try Again")
            fill: Theme.control
            onClicked: Library.refresh()
        }
    }

    Loader {
        id: hiddenLoader
        objectName: "hiddenLoader"
        anchors.fill: parent
        active: root.inHidden
        focus: active && !root.hiddenOpen
        sourceComponent: HiddenPane {
            current: root.current
            playing: viewer.active && viewer.video && viewer.player.playing
            onTold: text => root.told(text, "")
        }
    }

    Column {
        readonly property bool answered: contentSearch.status === ContentSearch.Status.Ready
                                         || contentSearch.status === ContentSearch.Status.Failed

        anchors.centerIn: parent
        spacing: 10
        visible: libraryAssets.count === 0 && !viewer.active && root.scope === Assets.Search
        width: Math.min(420, parent.width - 2 * Theme.margin)

        AppBusyIndicator {
            anchors.horizontalCenter: parent.horizontalCenter
            running: contentSearch.status === ContentSearch.Status.Searching
            visible: running
        }
        AppLabel {
            width: parent.width
            horizontalAlignment: Text.AlignHCenter
            visible: parent.answered
            text: contentSearch.status === ContentSearch.Status.Failed ? qsTr("Search is not available") : qsTr("No results")
            color: Theme.text
            font.pixelSize: 20
            font.weight: Font.Bold
        }
        AppLabel {
            width: parent.width
            horizontalAlignment: Text.AlignHCenter
            wrapMode: Text.Wrap
            visible: parent.answered
            text: contentSearch.status === ContentSearch.Status.Failed
                  ? Library.describe(contentSearch.problem)
                  : [qsTr("Nothing in your library matches %1.").arg(contentSearch.summary), root.onlyTextsNote].filter(part => part !== "").join(" ")
            color: Theme.secondaryText
            font.pixelSize: 14
        }
        IconButton {
            objectName: "clearFilters"
            anchors.horizontalCenter: parent.horizontalCenter
            height: 36
            visible: contentSearch.status === ContentSearch.Status.Ready && unfiltered.id !== contentSearch.query
            text: qsTr("Clear Filters")
            fill: Theme.control
            onClicked: root.clearFilters()
        }
    }

    // The date on the first photo of each day.
    Repeater {
        id: days
        // Converted once per change instead of once per label.
        readonly property var entries: timelineView.dayMarks
        model: 24

        Column {
            id: day
            required property int index
            readonly property var entry: days.entries[day.index]
            // Of its own, as the entry is another one in every frame and would have the words worked out again.
            readonly property int first: day.entry?.index ?? -1

            visible: day.entry !== undefined && !viewer.active
            x: day.entry ? day.entry.x + 12 : 0
            y: day.entry ? day.entry.y + 10 : 0
            width: day.entry ? day.entry.width - 24 - day.entry.taken : 0
            spacing: 1

            AppLabel {
                width: parent.width
                // Reading the count ties this to a reload, after which it may be another day.
                text: libraryAssets.count > 0 ? libraryAssets.dayText(day.first) : ""
                elide: Text.ElideRight
                color: Theme.text
                style: Text.Raised
                styleColor: Qt.rgba(0, 0, 0, 0.35)
                font.pixelSize: 17
                font.weight: Font.Bold
            }
            AppLabel {
                width: parent.width
                text: libraryAssets.count > 0 ? [libraryAssets.weekdayText(day.first), libraryAssets.placesText(day.first, Assets.Day)].filter(part => part !== "").join("  ·  ") : ""
                elide: Text.ElideRight
                color: Qt.rgba(1, 1, 1, 0.85)
                font.pixelSize: 13
                font.weight: Font.Medium
            }
        }
    }

    Scrubber {
        anchors.right: parent.right
        y: timelineView.topInset
        width: 94
        reach: timelineView.rightInset
        height: parent.height - y - timelineView.bottomInset
        timeline: timelineView
        autoHide: true
        mutedColor: Qt.rgba(1, 1, 1, 0.72)
        thumbColor: Theme.text
        thumbTextColor: "#111111"
        visible: !viewer.active && libraryAssets.count > 0
    }

    Rectangle {
        id: periodsPane
        anchors.fill: parent
        visible: root.period !== TimelinePage.AllPhotos
        color: root.ground

        Loader {
            anchors.fill: parent
            active: root.period === TimelinePage.Years
            focus: active
            sourceComponent: PeriodsView {
                assets: libraryAssets
                span: Assets.Year
                focus: true
                Component.onCompleted: showPeriodOf(root.periodFocus)
                onChosen: index => root.showPeriod(TimelinePage.Months, index)
            }
        }

        Loader {
            anchors.fill: parent
            active: root.period === TimelinePage.Months
            focus: active
            sourceComponent: PeriodsView {
                assets: libraryAssets
                span: Assets.Month
                focus: true
                Component.onCompleted: showPeriodOf(root.periodFocus)
                onChosen: index => root.showPeriod(TimelinePage.AllPhotos, index)
            }
        }
    }

    Item {
        id: header
        z: 2
        width: parent.width
        height: Theme.headerHeight
        // Where the buttons of the page begin.
        readonly property real toolsStart: libraryFilterButton.visible ? libraryFilterButton.x
                                           : selectRow.visible ? selectRow.x : selectRow.x + selectRow.width
        // Only the viewer hides its chrome; a timer left over from it must not hide the header.
        opacity: !viewer.active || root.controlsShown || viewerMenu.visible || viewerMoveMenu.visible
                 || viewerAlbumMenu.visible ? 1 : 0
        visible: opacity > 0
        Behavior on opacity { NumberAnimation { duration: Theme.slow } }

        // Keeps the viewer's controls readable on bright photos.
        Rectangle {
            width: parent.width
            height: 140
            opacity: viewer.active ? 1 : 0
            visible: opacity > 0
            Behavior on opacity { NumberAnimation { duration: Theme.fast } }
            gradient: Gradient {
                GradientStop { position: 0; color: Qt.rgba(0, 0, 0, 0.5) }
                GradientStop { position: 1; color: "transparent" }
            }
        }

        IconButton {
            id: backButton
            x: 16
            anchors.verticalCenter: parent.verticalCenter
            height: 44
            visible: root.backTitle !== "" && !viewer.active
            iconName: "back"
            text: root.backTitle
            onClicked: root.back()
        }

        PageTitle {
            id: pageTitle
            objectName: "pageTitle"
            readonly property bool failed: Library.problem !== Library.Problem.None && !Library.refreshing

            x: backButton.visible ? backButton.x + backButton.width + 12 : Theme.margin
            anchors.verticalCenter: parent.verticalCenter
            opacity: viewer.active ? 0 : 1
            visible: opacity > 0
            Behavior on opacity { NumberAnimation { duration: Theme.fast } }
            title: root.title
            detail: {
                if (picked.active)
                    return picked.count > 0 ? qsTr("%L1 selected").arg(picked.count) : qsTr("Select items")
                if (Library.refreshing)
                    return qsTr("Syncing…")
                if (Library.problem === Library.Problem.Offline)
                    return qsTr("Offline")
                const about = root.trip !== null ? [root.trip.hidden ? qsTr("Hidden") : "", root.trip.days].filter(part => part !== "").join("  ·  ")
                                                 : root.album?.about.join("  ·  ") ?? ""
                if (libraryAssets.count === 0)
                    return about
                // Out of date order, no month stands for what is in view.
                if (!libraryAssets.chronological)
                    return [qsTr("%Ln item(s)", "", libraryAssets.count), about].filter(part => part !== "").join("  ·  ")
                return root.monthInHeader ? libraryAssets.monthText(root.topMonth)
                       : root.person?.hidden ? qsTr("Hidden") : about
            }
            detailColor: failed ? Theme.danger : Theme.secondaryText
            room: (periodChoice.visible ? periodChoice.x : header.toolsStart) - 16 - x
        }

        Row {
            id: viewerTitle
            readonly property real room: viewerTools.x - 12 - x

            x: 16
            anchors.verticalCenter: parent.verticalCenter
            spacing: 10
            opacity: viewer.active ? 1 : 0
            visible: opacity > 0
            Behavior on opacity { NumberAnimation { duration: Theme.fast } }

            IconButton {
                id: viewerBack
                objectName: "viewerBack"
                readonly property bool compact: viewerDates.unfolded + viewerTitle.spacing + backMetrics.advanceWidth + icon.width
                                                + spacing + 30 > viewerTitle.room
                anchors.verticalCenter: parent.verticalCenter
                height: 44
                iconName: "back"
                text: compact ? "" : root.title
                tip: compact ? root.title : ""
                onClicked: viewer.close()

                TextMetrics {
                    id: backMetrics
                    font: viewerBack.font
                    text: root.title
                }
            }
            Column {
                id: viewerDates
                objectName: "viewerDates"
                readonly property real unfolded: Math.max(viewedDay.implicitWidth, viewedMoment.implicitWidth)
                anchors.verticalCenter: parent.verticalCenter
                width: Math.max(0, Math.min(unfolded, viewerTitle.room - viewerBack.width - viewerTitle.spacing))
                AppLabel {
                    id: viewedDay
                    width: parent.width
                    elide: Text.ElideRight
                    text: root.viewedDate
                    color: Theme.text
                    font.pixelSize: 15
                    font.weight: Font.Bold
                }
                AppLabel {
                    id: viewedMoment
                    width: parent.width
                    elide: Text.ElideRight
                    text: [root.viewedTime, root.viewedPlace, viewedInfo.addedToAlbum].filter(part => part !== "").join("  ·  ")
                    color: Qt.rgba(1, 1, 1, 0.7)
                    font.pixelSize: 12
                }
            }
        }

        Row {
            id: viewerTools
            objectName: "viewerTools"
            anchors.right: infoButton.visible ? infoButton.left : parent.right
            anchors.rightMargin: infoButton.visible ? 4 : 16
            anchors.verticalCenter: parent.verticalCenter
            spacing: 4
            opacity: viewer.active ? 1 : 0
            visible: opacity > 0
            Behavior on opacity { NumberAnimation { duration: Theme.fast } }

            AppLabel {
                anchors.verticalCenter: parent.verticalCenter
                visible: Library.readOnly
                rightPadding: 8
                text: qsTr("Read-only")
                color: Qt.rgba(1, 1, 1, 0.7)
                font.pixelSize: 13
                font.weight: Font.DemiBold
            }
            // At the left end, where they come and go without moving the others.
            IconButton {
                objectName: "copyTextButton"
                height: 44
                visible: textLayer.legible
                iconName: "copy"
                tip: qsTr("Copy all text")
                onClicked: textLayer.copyAll()
            }
            IconButton {
                objectName: "textButton"
                height: 44
                visible: textLayer.offered
                iconName: textLayer.offersText ? "text" : "qr-code"
                fill: textLayer.shown ? Qt.rgba(1, 1, 1, 0.16) : "transparent"
                tip: (!textLayer.offersCodes ? qsTr("Text in the photo (%1)")
                      : textLayer.offersText ? qsTr("Text and QR code in the photo (%1)")
                                             : qsTr("QR code in the photo (%1)")).arg(textKey.nativeText)
                Accessible.checkable: true
                Accessible.checked: textLayer.shown
                onClicked: textLayer.toggle()
            }
            IconButton {
                objectName: "addPersonButton"
                height: 44
                visible: faceLayer.named && faceLayer.canDraw
                iconName: "person-add"
                tip: qsTr("Add person (%1)").arg(personKey.nativeText)
                onClicked: faceLayer.draw(null)
            }
            IconButton {
                objectName: "favoriteButton"
                height: 44
                visible: !root.setApart && !viewer.albumOnly
                enabled: root.canChange
                iconName: "heart"
                color: root.viewedFavorite ? Theme.favorite : Theme.text
                tip: root.viewedFavorite ? qsTr("Unfavorite") : qsTr("Favorite")
                Accessible.checked: root.viewedFavorite
                onClicked: root.toggleFavorite()
            }
            IconButton {
                objectName: "editButton"
                height: 44
                visible: root.canEditViewed
                iconName: "edit"
                tip: qsTr("Edit (%1)").arg(editKey.nativeText)
                onClicked: root.edit()
            }
            IconButton {
                objectName: "trimButton"
                height: 44
                visible: root.canTrimViewed
                iconName: "scissors"
                tip: qsTr("Trim (%1)").arg(editKey.nativeText)
                onClicked: root.edit()
            }
            IconButton {
                objectName: "namesButton"
                height: 44
                visible: faceLayer.offered
                iconName: "names"
                fill: faceLayer.named ? Qt.rgba(1, 1, 1, 0.16) : "transparent"
                tip: qsTr("Names in the photo (%1)").arg(namesKey.nativeText)
                Accessible.checkable: true
                Accessible.checked: faceLayer.named
                onClicked: faceLayer.toggleNames()
            }
            IconButton {
                id: viewerAlbumButton
                objectName: "albumButton"
                height: 44
                visible: !faceLayer.offered && !root.setApart && !viewer.albumOnly
                enabled: root.canChange
                iconName: "album"
                tip: qsTr("Add to Album")
                ToolTip.visible: hovered && !viewerAlbumMenu.visible
                onClicked: viewerAlbumMenu.open()

                AlbumMenu {
                    id: viewerAlbumMenu
                    x: viewerAlbumButton.width - width
                    y: viewerAlbumButton.height + 6
                    excluded: root.inAlbum ? root.scopeId : ""
                    onChosen: id => root.addToAlbum(id)
                }
            }
            IconButton {
                height: 44
                visible: root.targetTrashed
                enabled: root.canChange
                text: qsTr("Restore")
                onClicked: root.restore()
            }
            IconButton {
                objectName: "unhideButton"
                height: 44
                visible: root.inHidden
                enabled: root.canChange
                iconName: "eye"
                tip: qsTr("Show again")
                onClicked: root.unhide()
            }
            IconButton {
                objectName: "trashButton"
                height: 44
                visible: !viewer.albumOnly
                enabled: root.canChange
                iconName: "trash"
                tip: root.targetTrashed ? qsTr("Delete Permanently…") : qsTr("Delete…")
                onClicked: root.remove()
            }
            IconButton {
                id: viewerMoreButton
                objectName: "viewerMoreButton"
                height: 44
                iconName: "more"
                tip: qsTr("More")
                ToolTip.visible: hovered && !viewerMenu.visible && !viewerMoveMenu.visible
                onClicked: viewerMenu.open()

                AppMenu {
                    id: viewerMenu
                    objectName: "viewerMenu"
                    // For the longest row in German with its key.
                    width: 342
                    x: viewerMoreButton.width - width
                    y: viewerMoreButton.height + 6

                    AppMenuItem {
                        objectName: "viewerSlideshowItem"
                        visible: !root.inHidden
                        iconName: "slideshow"
                        text: qsTr("Slideshow")
                        hint: slideshowKey.nativeText
                        onTriggered: root.showSlides()
                    }
                    AppMenuItem {
                        objectName: "viewerCompareItem"
                        readonly property bool alone: viewer.active && root.standsAlone(root.target())
                        visible: !root.setApart && (alone || viewer.stack.count >= Comparison.Least)
                        iconName: "grid"
                        text: alone ? qsTr("Compare with similar ones") : qsTr("Compare")
                        hint: compareKey.nativeText
                        onTriggered: root.compare()
                    }
                    AlbumMenu {
                        offered: faceLayer.offered && !root.setApart && !viewer.albumOnly
                        enabled: root.canChange
                        excluded: root.inAlbum ? root.scopeId : ""
                        onChosen: id => root.addToAlbum(id)
                    }
                    TurnMenu {
                        offered: root.canEditViewed
                        leftKey: turnLeftKey.nativeText
                        rightKey: turnRightKey.nativeText
                        onChosen: quarters => root.turn(quarters)
                    }
                    AppMenuItem {
                        objectName: "viewerVersionsItem"
                        visible: versionsKey.enabled
                        iconName: "bookmark"
                        text: qsTr("Versions")
                        hint: versionsKey.nativeText
                        onTriggered: root.toggleVersions()
                    }
                    ColourMenu {
                        objectName: "viewerColourMenu"
                        offered: root.canEditViewed
                        actions: colourActions
                        photos: () => root.photosOf(root.target())
                        onCopyChosen: root.copyColour()
                        onPasteChosen: root.pasteColour()
                    }
                    AppMenuItem {
                        visible: root.ofContent
                        iconName: "close"
                        text: photoMenu.denial
                        onTriggered: root.denyContent()
                    }
                    AppMenuItem {
                        objectName: "viewerContentsItem"
                        visible: root.canRecognise && viewedInfo.contents !== undefined
                        iconName: "recognise"
                        text: qsTr("Recognised as…")
                        onTriggered: root.correctContents()
                    }
                    MoveMenu {
                        offered: root.canMove && !viewer.albumOnly
                        key: moveKey.nativeText
                        keys: () => root.whole(root.target()).keys
                        onChosen: shared => root.move(shared)
                    }
                    AppMenuItem {
                        objectName: "viewerHideItem"
                        visible: root.canHide && !viewer.albumOnly
                        iconName: "eye-off"
                        text: qsTr("Hide…")
                        onTriggered: root.hide()
                    }
                    AppMenuItem {
                        objectName: "exportItem"
                        visible: viewer.savable
                        enabled: exporter.status !== Exporter.Status.Exporting
                        iconName: "export"
                        text: viewer.video ? qsTr("Export Video…") : qsTr("Export Original…")
                        hint: exportKey.nativeText
                        onTriggered: root.exportOriginal()
                    }
                    AppMenuItem {
                        objectName: "viewerCopiesItem"
                        visible: root.canCopy && !viewer.albumOnly
                        iconName: "image-down"
                        text: qsTr("Copy to pass on…")
                        onTriggered: root.makeCopies()
                    }
                }

                // What the key opens at once.
                MoveMenu {
                    id: viewerMoveMenu
                    x: viewerMoreButton.width - width
                    y: viewerMoreButton.height + 6
                    keys: () => root.whole(root.target()).keys
                    onChosen: shared => root.move(shared)
                }
            }
        }

        LibraryFilterButton {
            id: libraryFilterButton
            following: root.scope !== Assets.Library
            compact: {
                if (following)
                    return true
                const start = (selectRow.visible ? selectRow.x - 8 : selectRow.x + selectRow.width) - unfolded
                return start < 16 + (periodChoice.visible ? (header.width + periodChoice.width) / 2 : pageTitle.x + pageTitle.unfolded)
            }
            anchors.right: selectRow.visible ? selectRow.left : parent.right
            anchors.rightMargin: selectRow.visible ? 8 : Theme.margin + root.accountSpace
            anchors.verticalCenter: parent.verticalCenter
            opacity: viewer.active ? 0 : 1
            visible: opacity > 0 && root.libraryFiltered && offered
            Behavior on opacity { NumberAnimation { duration: Theme.fast } }
        }

        Row {
            id: selectRow
            objectName: "selectRow"
            anchors.right: parent.right
            anchors.rightMargin: Theme.margin + root.accountSpace
            anchors.verticalCenter: parent.verticalCenter
            spacing: 4
            opacity: viewer.active ? 0 : 1
            visible: opacity > 0 && root.period === TimelinePage.AllPhotos && (libraryAssets.count > 0 || root.person !== null
                                                                                         || (root.ofAlbum && root.album !== null)
                                                                                         || root.hiddenOpen)
            Behavior on opacity { NumberAnimation { duration: Theme.fast } }

            AppLabel {
                anchors.verticalCenter: parent.verticalCenter
                visible: root.inTrash && Library.readOnly && !picked.active
                text: qsTr("Read-only")
                color: Theme.secondaryText
                font.pixelSize: 13
                font.weight: Font.DemiBold
            }
            IconButton {
                height: 36
                visible: root.inTrash && !root.inNotice && !picked.active
                enabled: root.canChange
                text: qsTr("Empty Trash…")
                color: Theme.danger
                fill: Theme.control
                onClicked: emptyTrashDialog.open()
            }
            IconButton {
                height: 36
                visible: root.inNotice && !picked.active
                text: qsTr("Show Whole Trash")
                fill: Theme.control
                onClicked: root.showWholeTrash()
            }
            MainButton {
                height: 36
                visible: root.person?.name === "" && !picked.active
                text: qsTr("Add name…")
                onClicked: personActions.askName(root.person)
            }
            IconButton {
                objectName: "pageSlideshowButton"
                height: 36
                visible: libraryAssets.count > 0 && !picked.active && !root.inHidden
                iconName: "slideshow"
                tip: qsTr("Slideshow (%1)").arg(slideshowKey.nativeText)
                onClicked: root.showSlides()
            }
            AlbumOrderButton {
                objectName: "orderButton"
                visible: root.inAlbum && Library.backend === Library.Backend.Elea && libraryAssets.count > 1 && !picked.active
                order: libraryAssets.albumOrder
                onChosen: order => {
                    Library.setAlbumOrder(root.scopeId, order)
                    // Read before the change is told, which would keep the photo at the top in view.
                    libraryAssets.reload()
                    timelineView.scrollToIndex(0, root.headingTitleHeight)
                }
            }
            IconButton {
                objectName: "linksButton"
                height: 36
                visible: root.ofAlbum && root.album?.own === true && !picked.active
                iconName: "link"
                tip: qsTr("Links")
                onClicked: albumActions.askLinks(root.album)
            }
            PinButton {
                objectName: "pinButton"
                // An album, a person and a trip have it in their menu.
                pin: {
                    const kinds = {
                        [Assets.Favorites]: Library.PinKind.Favorites,
                        [Assets.Collection]: Library.PinKind.Collection,
                        [Assets.Place]: Library.PinKind.Place
                    }
                    const kind = picked.active ? undefined : kinds[root.scope]
                    return kind === undefined ? null : { kind, id: root.scopeId }
                }
            }
            IconButton {
                objectName: "selectButton"
                height: 36
                // Behind the actions of an album, which has enough beside them.
                visible: libraryAssets.count > 0 && !picked.active && !albumActionsButton.offered
                iconName: "select"
                tip: qsTr("Select")
                onClicked: picked.active = true
            }
            IconButton {
                id: personButton
                height: 36
                visible: root.person !== null && !picked.active
                iconName: "more"
                tip: qsTr("Actions for %1").arg(root.title)
                ToolTip.visible: hovered && !personMenu.visible
                onClicked: personMenu.open()

                PersonMenu {
                    id: personMenu
                    x: personButton.width - width
                    y: personButton.height + 6
                    actions: personActions
                    person: root.person
                }
            }
            IconButton {
                id: tripButton
                objectName: "tripButton"
                height: 36
                visible: root.trip !== null && !picked.active
                iconName: "more"
                tip: qsTr("Actions for %1").arg(root.title)
                ToolTip.visible: hovered && !tripMenu.visible
                onClicked: tripMenu.open()

                TripMenu {
                    id: tripMenu
                    x: tripButton.width - width
                    y: tripButton.height + 6
                    actions: tripActions
                    trip: root.trip
                }
            }
            IconButton {
                id: albumActionsButton
                objectName: "albumActionsButton"
                readonly property bool offered: root.ofAlbum && root.album !== null
                height: 36
                visible: offered && !picked.active
                iconName: "more"
                tip: qsTr("Actions for %1").arg(root.title)
                ToolTip.visible: hovered && !albumActionsMenu.visible
                onClicked: albumActionsMenu.open()

                AlbumActionsMenu {
                    id: albumActionsMenu
                    x: albumActionsButton.width - width
                    y: albumActionsButton.height + 6
                    actions: albumActions
                    album: root.album
                    onPage: true
                    canPick: libraryAssets.count > 0
                    onPickRequested: picked.active = true
                }
            }
            IconButton {
                objectName: "lockButton"
                height: 36
                visible: root.hiddenOpen && !picked.active
                iconName: "lock"
                tip: qsTr("Lock")
                onClicked: root.hiddenPane.lock()
            }
            MainButton {
                objectName: "doneButton"
                height: 36
                visible: picked.active && libraryAssets.count > 0
                text: qsTr("Done")
                onClicked: picked.active = false
            }
        }

        IconButton {
            id: infoButton
            anchors.right: parent.right
            anchors.rightMargin: 16
            anchors.verticalCenter: parent.verticalCenter
            height: 44
            opacity: viewer.active ? 1 : 0
            // Nothing more is known here of what is hidden.
            visible: opacity > 0 && !root.inHidden
            Behavior on opacity { NumberAnimation { duration: Theme.fast } }
            iconName: "info"
            tip: root.infoShown ? qsTr("Hide Info") : qsTr("Show Info")
            fill: root.infoShown ? Qt.rgba(1, 1, 1, 0.16) : "transparent"
            onClicked: root.infoShown = !root.infoShown
        }

        SegmentedControl {
            id: periodChoice
            objectName: "periodChoice"
            // In the middle, unless that is taken.
            x: Math.min((parent.width - width) / 2, header.toolsStart - 16 - width)
            anchors.verticalCenter: parent.verticalCenter
            visible: root.periodsAvailable && !viewer.active && libraryAssets.count > 0
            options: [
                { value: TimelinePage.Years, label: qsTr("Years") },
                { value: TimelinePage.Months, label: qsTr("Months") },
                { value: TimelinePage.AllPhotos, label: qsTr("All Photos") }
            ]
            current: root.period
            // From all photos, the cards open where the timeline is.
            onChosen: value => root.showPeriod(value, root.period === TimelinePage.AllPhotos ? timelineView.topIndex : root.periodFocus)
        }
    }

    EditBadge {
        id: editBadge
        objectName: "editBadge"
        x: 20
        y: Theme.headerHeight + 2
        info: viewedInfo
        original: viewer.original
        key: originalKey.nativeText
        opacity: viewer.active && needed && root.controlsShown ? 1 : 0
        visible: opacity > 0
        Behavior on opacity { NumberAnimation { duration: Theme.slow } }
    }

    PictureNote {
        objectName: "originalNote"
        anchors.horizontalCenter: parent.horizontalCenter
        anchors.horizontalCenterOffset: -viewer.rightInset / 2
        anchors.bottom: parent.bottom
        anchors.bottomMargin: 28 + (stackStrip.visible || versionStrip.visible ? root.stripRoom : 0) + (exportNotice.visible ? 60 : 0)
        maximumWidth: parent.width - viewer.rightInset - 160
        readonly property string versionNote: {
            switch (viewedVersions.note) {
            case PhotoVersions.Note.Loading:
                return qsTr("Loading the version")
            case PhotoVersions.Note.Failed:
                return qsTr("This version can’t be shown right now.")
            case PhotoVersions.Note.Unknown:
                return qsTr("Only a newer app can show this version.")
            }
            return ""
        }
        text: !viewer.active ? "" : [viewer.original.note, versionNote, viewer.detailNote].find(note => note !== "") ?? ""
        busy: viewer.original.loading || (viewer.original.note === ""
                                          && (viewedVersions.note === PhotoVersions.Note.Loading || viewer.loadsDetail))
    }

    // Stays while the rest steps aside, as what is seen is its.
    VersionStrip {
        id: versionStrip
        objectName: "versionStrip"
        anchors.horizontalCenter: parent.horizontalCenter
        anchors.horizontalCenterOffset: -viewer.rightInset / 2
        anchors.bottom: parent.bottom
        anchors.bottomMargin: 28
        maximumWidth: Math.min(720, parent.width - viewer.rightInset - 120)
        source: root.blurSource
        backdrop: root.backdrop
        tint: root.frostTint
        versions: viewedVersions
        shared: visible && Library.whereabouts([viewedVersions.key]).shared
        opacity: viewedVersions.open && viewer.active ? 1 : 0
        visible: opacity > 0
        Behavior on opacity { NumberAnimation { duration: Theme.fast } }
        onChosen: name => root.showVersion(name)
        onTold: text => root.told(text, "")
        onDropped: (text, undo) => root.versionDropped(text, undo)
        onClosed: root.toggleVersions()
    }

    StackStrip {
        id: stackStrip
        objectName: "stackStrip"
        anchors.horizontalCenter: parent.horizontalCenter
        anchors.horizontalCenterOffset: -viewer.rightInset / 2
        anchors.bottom: parent.bottom
        anchors.bottomMargin: viewer.video ? 92 : 28
        maximumWidth: Math.min(720, parent.width - viewer.rightInset - 120)
        source: root.blurSource
        backdrop: root.backdrop
        tint: root.frostTint
        stack: viewer.stack
        current: viewer.member
        canChange: root.canChange
        keyHint: keyPhotoKey.nativeText
        opacity: viewer.active && viewer.member >= 0 && root.controlsShown && !versionStrip.visible ? 1 : 0
        visible: opacity > 0
        Behavior on opacity { NumberAnimation { duration: Theme.slow } }
        onChosen: index => viewer.showMember(index)
        onKeyPhotoChosen: Library.setKeyPhoto(Number(viewer.key))
    }

    VideoControls {
        anchors.horizontalCenter: parent.horizontalCenter
        anchors.horizontalCenterOffset: -viewer.rightInset / 2
        anchors.bottom: parent.bottom
        anchors.bottomMargin: 28
        width: Math.min(560, parent.width - viewer.rightInset - 120)
        source: root.blurSource
        backdrop: root.backdrop
        tint: root.frostTint
        player: viewer.player
        offersOriginal: viewer.offersOriginal
        playsOriginal: viewer.playsOriginal
        onQualityChosen: original => viewer.playOriginal(original)
        opacity: viewer.active && viewer.video && (root.chromeVisible || choosing || !player.playing) ? 1 : 0
        visible: opacity > 0
        Behavior on opacity { NumberAnimation { duration: Theme.slow } }
    }

    Frost {
        id: exportNotice
        objectName: "exportNotice"
        property bool video: false
        anchors.horizontalCenter: parent.horizontalCenter
        anchors.horizontalCenterOffset: -viewer.rightInset / 2
        anchors.bottom: parent.bottom
        // Above the dock, the bar for picked photos, the video controls or the photos of a stack; only below a still
        // outside a stack is the space free.
        anchors.bottomMargin: !viewer.active ? 92 : 28 + (viewer.video ? 64 : 0) + root.stripRoom
        width: noticeRow.implicitWidth + 24
        height: 48
        source: root.blurSource
        backdrop: root.backdrop
        tint: root.frostTint
        opacity: exporter.status === Exporter.Status.Exporting || exportNoticeTimer.running ? 1 : 0
        visible: opacity > 0
        Behavior on opacity { NumberAnimation { duration: Theme.slow } }

        Row {
            id: noticeRow
            anchors.centerIn: parent
            spacing: 10

            AppBusyIndicator {
                anchors.verticalCenter: parent.verticalCenter
                width: 24
                height: 24
                running: exporter.status === Exporter.Status.Exporting
                visible: running
            }
            AppLabel {
                anchors.verticalCenter: parent.verticalCenter
                text: {
                    switch (exporter.status) {
                    case Exporter.Status.Exporting:
                        return exporter.waiting ? qsTr("The server is still making the trimmed video…")
                             : exportNotice.video ? qsTr("Exporting the video…") : qsTr("Exporting the original…")
                    case Exporter.Status.Done:
                        return qsTr("Saved as %1").arg(exporter.fileName)
                    case Exporter.Status.Failed:
                        return (exportNotice.video ? qsTr("The video could not be exported. %1")
                                                   : qsTr("The original could not be exported. %1"))
                            .arg(Library.describeLive(exporter.problem))
                    }
                    return ""
                }
                color: Theme.text
                font.pixelSize: 14
                font.weight: Font.Medium
            }
            IconButton {
                anchors.verticalCenter: parent.verticalCenter
                height: 36
                visible: exporter.status === Exporter.Status.Done
                text: qsTr("Show in Folder")
                fill: Theme.control
                onClicked: Qt.openUrlExternally(exporter.folder)
            }
            IconButton {
                objectName: "cancelExport"
                anchors.verticalCenter: parent.verticalCenter
                height: 36
                visible: exporter.status === Exporter.Status.Exporting
                text: qsTr("Cancel")
                fill: Theme.control
                onClicked: exporter.cancel()
            }
        }
    }

    // What can be done with the picked photos, where the dock is otherwise.
    Frost {
        id: actionBar
        objectName: "actionBar"
        anchors.horizontalCenter: parent.horizontalCenter
        anchors.bottom: parent.bottom
        anchors.bottomMargin: 26
        width: actionRow.implicitWidth + 16
        height: 60
        source: root.blurSource
        backdrop: root.backdrop
        tint: root.frostTint
        opacity: picked.active && !viewer.active ? 1 : 0
        visible: opacity > 0
        Behavior on opacity { NumberAnimation { duration: 220 } }

        component Action: IconButton {
            height: 44
            enabled: root.canChange && picked.count > 0 && root.ownsTarget
        }

        Row {
            id: actionRow
            anchors.centerIn: parent
            spacing: 4

            AppLabel {
                anchors.verticalCenter: parent.verticalCenter
                visible: Library.readOnly
                leftPadding: 12
                rightPadding: 8
                text: qsTr("This account is read-only.")
                color: Theme.secondaryText
                font.pixelSize: 14
                font.weight: Font.Medium
            }
            Action {
                objectName: "favoriteAction"
                visible: !root.setApart && !root.takesOut && root.person === null && !root.ofContent
                iconName: "heart"
                color: picked.allFavorite ? Theme.favorite : Theme.text
                tip: picked.allFavorite ? qsTr("Unfavorite") : qsTr("Favorite")
                Accessible.checked: picked.allFavorite
                onClicked: root.toggleFavorite()
            }
            Action {
                objectName: "removeFromAlbumAction"
                visible: root.takesOut
                enabled: root.canChange && picked.allRemovable
                iconName: "minus"
                tip: qsTr("Remove from Album")
                onClicked: root.removeFromAlbum()
            }
            Action {
                visible: root.person !== null
                iconName: "close"
                tip: photoMenu.notThem
                onClicked: root.rejectPerson()
            }
            Action {
                objectName: "denyContentAction"
                visible: root.ofContent
                iconName: "close"
                tip: photoMenu.denial
                onClicked: root.denyContent()
            }
            Action {
                visible: !root.setApart
                iconName: "album"
                tip: qsTr("Add to Album")
                ToolTip.visible: hovered && !albumMenu.visible
                onClicked: albumMenu.open()

                AlbumMenu {
                    id: albumMenu
                    y: -height - 12
                    transformOrigin: Item.Bottom
                    excluded: root.inAlbum ? root.scopeId : ""
                    onChosen: id => root.addToAlbum(id)
                }
            }
            Action {
                visible: root.targetTrashed
                text: qsTr("Restore")
                onClicked: root.restore()
            }
            Action {
                objectName: "unhideAction"
                visible: root.inHidden
                iconName: "eye"
                tip: qsTr("Show again")
                onClicked: root.unhide()
            }
            Action {
                iconName: "trash"
                tip: root.targetTrashed ? qsTr("Delete Permanently…") : qsTr("Delete…")
                onClicked: root.remove()
            }
            Action {
                id: moreAction
                objectName: "moreAction"
                enabled: picked.count > 0
                iconName: "more"
                tip: qsTr("More")
                ToolTip.visible: hovered && !photoMenu.visible && !pickedMoveMenu.visible
                onClicked: photoMenu.showRest(moreAction)

                // What the key opens at once.
                MoveMenu {
                    id: pickedMoveMenu
                    y: -height - 12
                    transformOrigin: Item.Bottom
                    keys: () => root.whole(root.target()).keys
                    onChosen: shared => root.move(shared)
                }
            }
        }
    }

    // What a right click or the menu key offers for a photo, or for every picked one if it is one
    // of them. Opened from the bar for the picked ones, it holds what the bar has no room for.
    AppMenu {
        id: photoMenu
        objectName: "photoMenu"
        // For the longest row in German with its key.
        width: 314
        // Untyped for the same reason as target().
        property var target: ({ keys: [], picked: false })
        property int index: -1
        property bool rest: false
        readonly property bool single: !target.picked
        readonly property bool video: libraryAssets.isVideo(index)
        readonly property bool edited: libraryAssets.isEdited(index)
        readonly property bool favorite: root.allFavorite(target.keys)
        readonly property bool trashed: root.inTrash || (root.inHidden && root.untrashed(target.keys).length === 0)
        // As TimelinePage.ownsTarget.
        readonly property bool owned: !root.inAlbum || !(single ? libraryAssets.isAlbumOnly(index) : picked.anyAlbumOnly)
        // Edits of several photos leave out what is not the user's.
        readonly property bool partlyOwned: single ? owned : !picked.allAlbumOnly
        // The photo somebody chose to stand for the album.
        readonly property bool isCover: root.album?.coverChosen === true && Number(target.keys[0]) === root.album.cover
        readonly property string notThem: (root.person?.name ?? "") !== "" ? qsTr("Not %1").arg(root.person.name)
                                                                           : qsTr("Not this person")

        readonly property string denial: root.ofContent ? contentActions.denial(root.content) : ""

        function show(index: int, position: point) {
            const key = libraryAssets.assetKey(index)
            photoMenu.rest = false
            photoMenu.index = index
            photoMenu.target = picked.contains(key) ? { keys: picked.keys(), picked: true } : { keys: [key], picked: false }
            photoMenu.popup(timelineView, position)
        }

        function showRest(button: Item) {
            photoMenu.rest = true
            photoMenu.index = -1
            photoMenu.target = { keys: picked.keys(), picked: true }
            photoMenu.popup(button, Qt.point(button.width - photoMenu.width, 0))
            // As high as what is left of it, once that is laid out.
            photoMenu.y = Qt.binding(() => -photoMenu.height - 12)
        }

        transformOrigin: photoMenu.rest ? Item.BottomRight : Item.TopLeft

        AppMenuItem {
            enabled: false
            visible: Library.readOnly
            text: qsTr("This account is read-only.")
        }
        AppMenuItem {
            enabled: false
            visible: !photoMenu.single && !photoMenu.rest
            text: qsTr("%Ln item(s) selected", "", photoMenu.target.keys.length)
        }
        AppMenuItem {
            visible: photoMenu.single
            iconName: "open"
            text: qsTr("Open")
            hint: openKey.nativeText
            onTriggered: viewer.show(photoMenu.index)
        }
        AppMenuItem {
            objectName: "slideshowItem"
            visible: !root.inHidden
            iconName: "slideshow"
            text: qsTr("Slideshow")
            hint: slideshowKey.nativeText
            onTriggered: root.showSlides(photoMenu.target)
        }
        AppMenuItem {
            objectName: "compareItem"
            readonly property bool alone: root.standsAlone(photoMenu.target)
            visible: !root.setApart && (alone || photoMenu.target.keys.length > 1
                                        || libraryAssets.stackSize(libraryAssets.indexOfKey(photoMenu.target.keys[0] ?? -1)) > 1)
            iconName: "grid"
            text: alone ? qsTr("Compare with similar ones") : qsTr("Compare")
            hint: compareKey.nativeText
            onTriggered: root.compare(photoMenu.target)
        }
        AppMenuSeparator {
            visible: !(photoMenu.rest && (root.setApart || !photoMenu.partlyOwned))
        }
        AppMenuItem {
            // Where something else takes its place in the bar, it is part of the rest.
            visible: !root.setApart && photoMenu.owned && (!photoMenu.rest || root.takesOut || root.person !== null || root.ofContent)
            enabled: root.canChange
            iconName: "heart"
            text: photoMenu.favorite ? qsTr("Unfavorite") : qsTr("Favorite")
            hint: favoriteKey.nativeText
            onTriggered: root.toggleFavorite(photoMenu.target)
        }
        AlbumMenu {
            id: photoAlbumMenu
            offered: photoMenu.owned && !photoMenu.rest
            enabled: root.canChange && !root.setApart
            excluded: root.inAlbum ? root.scopeId : ""
            onChosen: id => root.addToAlbum(id, photoMenu.target)
        }
        AppMenuItem {
            visible: root.takesOut && !photoMenu.rest && (photoMenu.single ? libraryAssets.isRemovable(photoMenu.index) : picked.allRemovable)
            enabled: root.canChange
            iconName: "minus"
            text: qsTr("Remove from Album")
            onTriggered: root.removeFromAlbum(photoMenu.target)
        }
        AppMenuItem {
            objectName: "coverItem"
            visible: root.ofAlbum && root.album?.own === true && photoMenu.single
            enabled: root.canChange
            iconName: "photos"
            text: photoMenu.isCover ? qsTr("Choose album cover automatically") : qsTr("Use as album cover")
            onTriggered: root.setCover(photoMenu.isCover ? -1 : photoMenu.target.keys[0])
        }
        AppMenuItem {
            visible: root.person !== null && !photoMenu.rest
            iconName: "close"
            text: photoMenu.notThem
            onTriggered: root.rejectPerson(photoMenu.target)
        }
        AppMenuItem {
            visible: root.person !== null
            iconName: "person-add"
            text: qsTr("Somebody else…")
            onTriggered: root.askWhoElse(photoMenu.target)
        }
        AppMenuItem {
            objectName: "denyContentItem"
            visible: root.ofContent && !photoMenu.rest
            iconName: "close"
            text: photoMenu.denial
            onTriggered: root.denyContent(photoMenu.target)
        }
        AppMenuItem {
            visible: !root.setApart && photoMenu.owned
            enabled: root.canChange
            iconName: "archive"
            text: root.inArchive ? qsTr("Unarchive") : qsTr("Archive")
            onTriggered: root.toggleArchived(photoMenu.target)
        }
        AppMenuItem {
            visible: root.canEdit && photoMenu.owned && photoMenu.single && !photoMenu.video
            iconName: "edit"
            text: qsTr("Edit…")
            hint: editKey.nativeText
            onTriggered: root.edit(photoMenu.target)
        }
        AppMenuItem {
            objectName: "trimItem"
            visible: root.canTrim && photoMenu.owned && photoMenu.single && photoMenu.video
            iconName: "scissors"
            text: qsTr("Trim…")
            hint: editKey.nativeText
            onTriggered: root.edit(photoMenu.target)
        }
        TurnMenu {
            objectName: "photoTurnMenu"
            offered: root.canEdit && photoMenu.partlyOwned && !(photoMenu.single && photoMenu.video)
            leftKey: turnLeftKey.nativeText
            rightKey: turnRightKey.nativeText
            onChosen: quarters => root.turn(quarters, photoMenu.target)
        }
        AppMenuItem {
            objectName: "lookItem"
            visible: root.canEdit && photoMenu.partlyOwned && !(photoMenu.single && photoMenu.video)
            iconName: "swatches"
            text: qsTr("Lay a look over it…")
            onTriggered: root.askLook(photoMenu.target)
        }
        ColourMenu {
            objectName: "photoColourMenu"
            offered: root.canEdit && photoMenu.partlyOwned && !(photoMenu.single && photoMenu.video)
            actions: colourActions
            photos: () => root.photosOf(photoMenu.target)
            onCopyChosen: root.copyColour(photoMenu.target)
            onPasteChosen: root.pasteColour(photoMenu.target)
        }
        AppMenuItem {
            visible: root.canEdit && photoMenu.owned && photoMenu.single && photoMenu.edited
            iconName: "reset"
            text: qsTr("Back to the original")
            onTriggered: root.resetEdit(photoMenu.target)
        }
        AppMenuItem {
            objectName: "untrimItem"
            visible: root.canTrim && photoMenu.owned && photoMenu.single && photoMenu.video && Library.isTrimmed(photoMenu.target.keys[0])
            iconName: "reset"
            text: qsTr("Show the whole video")
            onTriggered: root.untrim(photoMenu.target)
        }
        AppMenuItem {
            visible: root.canCorrect && photoMenu.owned
            iconName: "clock"
            text: qsTr("Adjust date and time…")
            hint: timeKey.nativeText
            onTriggered: root.correctTime(photoMenu.target)
        }
        AppMenuItem {
            visible: root.canCorrect && photoMenu.owned
            iconName: "pin"
            text: qsTr("Adjust location…")
            hint: locationKey.nativeText
            onTriggered: root.correctLocation(photoMenu.target)
        }
        AppMenuItem {
            objectName: "contentsItem"
            visible: root.canRecognise && photoMenu.target.keys.length === 1 && contentActions.knows(photoMenu.target.keys[0])
            iconName: "recognise"
            text: qsTr("Recognised as…")
            onTriggered: root.correctContents(photoMenu.target)
        }
        AppMenuItem {
            objectName: "labelsItem"
            visible: root.canLabel && Library.tellsLabels && photoMenu.owned
            iconName: "star"
            text: qsTr("Stars and keywords…")
            onTriggered: root.changeLabels(photoMenu.target)
        }
        MoveMenu {
            offered: root.canMove && photoMenu.owned
            key: moveKey.nativeText
            keys: () => root.whole(photoMenu.target).keys
            onChosen: shared => root.move(shared, photoMenu.target)
        }
        AppMenuItem {
            objectName: "hideItem"
            visible: root.canHide && photoMenu.owned
            iconName: "eye-off"
            text: qsTr("Hide…")
            onTriggered: root.hide(photoMenu.target)
        }
        AppMenuItem {
            objectName: "unhideItem"
            visible: root.inHidden && !photoMenu.rest
            enabled: root.canChange
            iconName: "eye"
            text: qsTr("Show again")
            onTriggered: root.unhide(photoMenu.target)
        }
        AppMenuItem {
            visible: photoMenu.single && libraryAssets.isSavable(photoMenu.index)
            enabled: exporter.status !== Exporter.Status.Exporting
            iconName: "export"
            text: photoMenu.video ? qsTr("Export Video…") : qsTr("Export Original…")
            onTriggered: root.exportOriginal(photoMenu.target.keys[0])
        }
        AppMenuItem {
            objectName: "copiesItem"
            visible: root.canCopy && photoMenu.owned
            enabled: photoMenu.target.keys.length <= copiesActions.most
            iconName: "image-down"
            text: qsTr("Copy to pass on…")
            onTriggered: root.makeCopies(photoMenu.target)
        }
        MenuNote {
            objectName: "copiesNote"
            visible: root.canCopy && photoMenu.owned && photoMenu.target.keys.length > copiesActions.most
            width: photoMenu.availableWidth
            text: qsTr("Select at most %1 to make copies of them.").arg(copiesActions.most)
        }
        AppMenuSeparator {
            visible: !photoMenu.rest
        }
        AppMenuItem {
            visible: photoMenu.trashed && !photoMenu.rest
            enabled: root.canChange
            iconName: "undo"
            text: qsTr("Restore")
            onTriggered: root.restore(photoMenu.target)
        }
        AppMenuItem {
            visible: photoMenu.owned && !photoMenu.rest
            enabled: root.canChange
            iconName: "trash"
            text: photoMenu.trashed ? qsTr("Delete Permanently…") : qsTr("Delete…")
            hint: deleteKey.nativeText
            onTriggered: root.remove(photoMenu.target)
        }
        AppMenuSeparator {}
        AppMenuItem {
            visible: photoMenu.single
            iconName: "select"
            text: qsTr("Select")
            onTriggered: picked.toggle(photoMenu.index)
        }
        AppMenuItem {
            iconName: "check"
            text: qsTr("Select All")
            hint: selectAllKey.nativeText
            onTriggered: picked.selectAll()
        }
        AppMenuItem {
            visible: picked.count > 0
            iconName: "close"
            text: qsTr("Deselect All")
            hint: deselectAllKey.nativeText
            onTriggered: picked.clear()
        }
    }

    InfoPanel {
        id: infoPanel
        anchors.right: parent.right
        anchors.rightMargin: 12
        y: Theme.headerHeight
        width: 340
        height: Math.min(contentHeight, parent.height - y - anchors.rightMargin)
        source: root.blurSource
        backdrop: root.backdrop
        tint: root.frostTint
        assets: viewer.shown
        index: viewer.shownIndex
        info: viewedInfo
        actions: personActions
        enabled: !faceLayer.drawing
        canCorrect: root.canCorrect && !viewer.albumOnly
        canRecognise: root.canRecognise
        canLabel: root.canLabel
        canChange: !root.setApart
        faceMenuShown: faceMenu.visible
        opacity: root.infoShown && viewer.active ? 1 : 0
        visible: opacity > 0
        transform: Translate { x: (1 - infoPanel.opacity) * 40 }
        Behavior on opacity { NumberAnimation { duration: Theme.slow; easing.type: Easing.OutCubic } }
        onOpened: (scope, id, title) => root.opened(scope, id, title)
        onTimeRequested: root.correctTime()
        onLocationRequested: root.correctLocation()
        onContentsRequested: root.correctContents()
        onLabelsRequested: {
            labelsDialog.active = true;
            (labelsDialog.item as LabelsDialog).open()
        }
        onHistoryRequested: root.edit(root.target(), true)
        onResetRequested: root.resetEdit()
        onUntrimRequested: root.untrim()
        onFaceMenuRequested: (face, button) => faceMenu.show(face, button, true)
    }

    Frost {
        x: 20
        anchors.verticalCenter: parent.verticalCenter
        width: 48
        height: 48
        source: root.blurSource
        backdrop: root.backdrop
        tint: root.frostTint
        opacity: viewer.active && root.controlsShown && viewer.index > 0 ? 1 : 0
        visible: opacity > 0
        Behavior on opacity { NumberAnimation { duration: Theme.slow } }
        IconButton { anchors.fill: parent; iconName: "previous"; tip: qsTr("Previous"); onClicked: viewer.step(-1) }
    }

    Frost {
        anchors.right: parent.right
        anchors.rightMargin: 20 + viewer.rightInset
        anchors.verticalCenter: parent.verticalCenter
        width: 48
        height: 48
        source: root.blurSource
        backdrop: root.backdrop
        tint: root.frostTint
        opacity: viewer.active && root.controlsShown && viewer.index < libraryAssets.count - 1 ? 1 : 0
        visible: opacity > 0
        Behavior on opacity { NumberAnimation { duration: Theme.slow } }
        IconButton { anchors.fill: parent; iconName: "next"; tip: qsTr("Next"); onClicked: viewer.step(1) }
    }

    // Above everything else of the page.
    Loader {
        id: photoEditor
        objectName: "photoEditor"
        z: 3
        anchors.fill: parent
        active: false
        focus: active

        function open(photo: real, history: bool) {
            viewer.original.peek.end()
            photoEditor.active = true
            const view = photoEditor.item as PhotoEditorView
            view.editor.key = photo
            view.historyShown = history
            view.forceActiveFocus()
        }

        sourceComponent: PhotoEditorView {
            onClosed: {
                photoEditor.active = false
                if (!viewer.active)
                    timelineView.forceActiveFocus()
            }
            onSaved: (text, undo) => root.edited(text, undo)
            onVersionDropped: (text, undo) => root.versionDropped(text, undo)
        }
    }

    Loader {
        id: trimEditor
        objectName: "trimEditor"
        z: 3
        anchors.fill: parent
        active: false
        focus: active

        function open(video: real, history: bool) {
            viewer.player.halt()
            trimEditor.active = true
            const view = trimEditor.item as TrimEditorView
            view.open(video)
            view.historyShown = history
            view.forceActiveFocus()
        }

        sourceComponent: TrimEditorView {
            onClosed: {
                trimEditor.active = false
                if (!viewer.active)
                    timelineView.forceActiveFocus()
            }
            onSaved: (text, undo) => root.trimmed(text, undo)
        }
    }

    Loader {
        id: slideshow
        objectName: "slideshow"
        z: 4
        anchors.fill: parent
        active: false
        focus: active

        function open(from: int, only) {
            viewer.original.peek.end()
            viewer.player.halt()
            slideshow.active = true;
            (slideshow.item as SlideshowView).start(libraryAssets, from, only)
        }

        sourceComponent: SlideshowView {
            source: root.blurSource
            backdrop: root.backdrop
            tint: root.frostTint
            onEnded: index => {
                Qt.callLater(slideshow.close)
                if (index < 0)
                    return
                if (viewer.active) {
                    viewer.step(index - viewer.index)
                } else {
                    timelineView.reveal(index)
                    timelineView.selectedIndex = index
                }
            }
        }

        function close() {
            slideshow.active = false
            if (!viewer.active)
                timelineView.forceActiveFocus()
        }
    }

    Loader {
        id: comparison
        objectName: "comparison"
        z: 3
        anchors.fill: parent
        active: false
        focus: active

        // Whether there is enough to compare. Untyped for the same reason as target().
        function open(keys, from): bool {
            viewer.original.peek.end()
            viewer.player.halt()
            comparison.active = true
            if ((comparison.item as ComparisonView).start(libraryAssets, keys, from))
                return true
            comparison.close()
            return false
        }

        function close() {
            comparison.active = false
            if (!viewer.active)
                timelineView.forceActiveFocus()
        }

        sourceComponent: ComparisonView {
            current: root.current
            keepsTrash: root.keepsTrash
            onClosed: Qt.callLater(comparison.close)
            onTold: text => root.told(text, "")
            onTrashed: keys => root.trashed(keys)
            onRelabelled: (count, stars, undo) => root.labelled(count, stars, undo)
            onLabelsRequested: key => root.changeLabels({ keys: [key], picked: false })
        }
    }

    Shortcut { sequences: [StandardKey.Cancel]; enabled: root.takesKeys && viewer.active; onActivated: textLayer.hasSelection ? textLayer.clearSelection() : root.stepBack() }
    Shortcut { sequences: [StandardKey.Cancel]; enabled: root.takesKeys && !viewer.active && picked.active; onActivated: picked.active = false }
    Shortcut { sequences: [StandardKey.Cancel]; enabled: root.takesKeys && !viewer.active && !picked.active && root.backTitle !== ""; onActivated: root.back() }
    Shortcut { id: selectAllKey; sequences: [StandardKey.SelectAll]; enabled: root.takesKeys && !viewer.active && root.period === TimelinePage.AllPhotos && libraryAssets.count > 0; onActivated: picked.selectAll() }
    Shortcut { id: deleteKey; sequences: [StandardKey.Delete, "Backspace"]; enabled: root.takesKeys && root.canChange && root.ownsTarget && (viewer.active || picked.count > 0); onActivated: root.remove() }
    // As in Apple Photos.
    Shortcut { id: favoriteKey; sequence: "."; enabled: root.takesKeys && root.canChange && root.ownsTarget && !root.setApart && (viewer.active || picked.count > 0); onActivated: root.toggleFavorite() }
    Shortcut { id: moveKey; sequence: "M"; enabled: root.takesKeys && root.canMove && root.ownsTarget && (viewer.active || picked.count > 0); onActivated: viewer.active ? viewerMoveMenu.open() : pickedMoveMenu.open() }
    Shortcut { id: timeKey; sequence: "T"; enabled: root.takesKeys && root.canCorrect && root.ownsTarget && (viewer.active || picked.count > 0); onActivated: root.correctTime() }
    Shortcut { id: locationKey; sequence: "L"; enabled: root.takesKeys && root.canCorrect && root.ownsTarget && (viewer.active || picked.count > 0); onActivated: root.correctLocation() }
    Shortcut { id: editKey; sequence: "E"; enabled: root.takesKeys && (root.canEditViewed || root.canTrimViewed || (root.canEdit && root.ownsTarget && !viewer.active && picked.count === 1)); onActivated: root.edit() }
    Shortcut { id: slideshowKey; sequence: "S"; enabled: root.takesKeys && !root.inHidden && libraryAssets.count > 0 && (viewer.active || root.period === TimelinePage.AllPhotos); onActivated: root.showSlides() }
    Shortcut { id: compareKey; sequence: "K"; autoRepeat: false; enabled: root.takesKeys && !root.setApart && (viewer.active || picked.count > 0); onActivated: root.compare() }
    Shortcut { id: turnRightKey; sequence: "R"; enabled: root.takesKeys && (root.canEditViewed || (root.canEdit && !viewer.active && picked.count > 0 && !picked.allAlbumOnly)); onActivated: root.turn(1) }
    Shortcut { id: turnLeftKey; sequence: "Shift+R"; enabled: turnRightKey.enabled; onActivated: root.turn(3) }
    // The first of their sequences is what the menus show. Text fields keep those with Ctrl for themselves.
    Shortcut { id: copyColourKey; sequences: textLayer.selectable ? ["C"] : ["C", StandardKey.Copy]; enabled: root.takesKeys && root.canEdit && (viewer.active ? !viewer.albumOnly : picked.count > 0 && !picked.allAlbumOnly); onActivated: root.copyColour() }
    Shortcut { id: pasteColourKey; sequences: ["V", StandardKey.Paste]; enabled: copyColourKey.enabled; onActivated: root.pasteColour() }
    Shortcut { id: versionsKey; sequence: "Shift+V"; autoRepeat: false; enabled: root.takesKeys && root.canEditViewed && viewedVersions.offered; onActivated: root.toggleVersions() }
    Shortcut { sequences: ["Menu", "Shift+F10"]; enabled: root.takesKeys && viewedVersions.open; onActivated: versionStrip.openMenu() }
    Shortcut { id: originalKey; sequence: "O"; autoRepeat: false; enabled: root.takesKeys && viewer.active && viewer.knowsOriginal && !root.inHidden; onActivated: viewer.original.peek.press() }
    Shortcut { sequence: "Z"; autoRepeat: false; enabled: root.takesKeys && viewer.active && !viewer.video; onActivated: viewer.toggleZoom() }
    Shortcut { id: textKey; sequence: "W"; enabled: root.takesKeys && textLayer.offered; onActivated: textLayer.toggle() }
    // While the text shows, these are for it.
    Shortcut { id: copyTextKey; sequences: [StandardKey.Copy]; enabled: root.takesKeys && textLayer.selectable; onActivated: textLayer.copy() }
    Shortcut { id: allTextKey; sequences: [StandardKey.SelectAll]; enabled: root.takesKeys && textLayer.selectable; onActivated: textLayer.selectAll() }
    Shortcut { id: namesKey; sequence: "N"; enabled: root.takesKeys && faceLayer.offered; onActivated: faceLayer.toggleNames() }
    Shortcut { id: personKey; sequence: "P"; enabled: root.takesKeys && faceLayer.canDraw; onActivated: faceLayer.draw(null) }
    // As in the grid, the space bar opens and closes a photo; a video it plays and pauses.
    Shortcut { sequence: "Space"; enabled: root.takesKeys && viewer.active; onActivated: viewer.video ? viewer.togglePlayback() : viewer.close() }
    Shortcut { sequences: ["I", "Ctrl+I"]; enabled: root.takesKeys && viewer.active && !root.inHidden; onActivated: root.infoShown = !root.infoShown }
    Shortcut { id: exportKey; sequence: "Ctrl+Shift+E"; enabled: root.takesKeys && viewer.active && exporter.status !== Exporter.Status.Exporting; onActivated: root.exportOriginal() }
    Shortcut { sequence: "Left"; enabled: root.takesKeys && viewer.active; onActivated: viewedVersions.open ? versionStrip.step(-1) : viewer.step(-1) }
    Shortcut { sequence: "Right"; enabled: root.takesKeys && viewer.active; onActivated: viewedVersions.open ? versionStrip.step(1) : viewer.step(1) }
    // Through the photos of a stack, the earliest at the top.
    Shortcut { sequence: "Up"; enabled: root.takesKeys && viewer.active && viewer.member >= 0; onActivated: viewer.showMember(viewer.member - 1) }
    Shortcut { sequence: "Down"; enabled: root.takesKeys && viewer.active && viewer.member >= 0; onActivated: viewer.showMember(viewer.member + 1) }
    Shortcut {
        id: keyPhotoKey
        sequence: "Shift+K"
        enabled: root.takesKeys && root.canChange && viewer.active && viewer.member >= 0 && viewer.member !== viewer.stack.keyPhoto
        onActivated: Library.setKeyPhoto(Number(viewer.key))
    }
    Shortcut { id: openKey; sequences: ["Return", "Enter"]; enabled: root.takesKeys && !viewer.active && root.period === TimelinePage.AllPhotos && timelineView.selectedIndex >= 0; onActivated: viewer.show(timelineView.selectedIndex) }
    // While picking, the space bar picks the photo under the keyboard cursor instead of opening it.
    Shortcut {
        sequence: "Space"
        enabled: root.takesKeys && !viewer.active && root.period === TimelinePage.AllPhotos && timelineView.selectedIndex >= 0
        onActivated: picked.active ? picked.toggle(timelineView.selectedIndex) : viewer.show(timelineView.selectedIndex)
    }
    Shortcut { id: deselectAllKey; sequences: [StandardKey.Deselect]; enabled: root.takesKeys && !viewer.active && picked.count > 0; onActivated: picked.clear() }
    // The menu of the photo under the keyboard cursor.
    Shortcut {
        sequences: ["Menu", "Shift+F10"]
        enabled: root.takesKeys && !viewer.active && root.period === TimelinePage.AllPhotos && timelineView.selectedIndex >= 0
        onActivated: {
            const tile = timelineView.tileRect(timelineView.selectedIndex)
            photoMenu.show(timelineView.selectedIndex, Qt.point(tile.x + tile.width / 2, tile.y + tile.height / 2))
        }
    }
}
