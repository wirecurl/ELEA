import QtQuick
import QtQuick.Controls.Basic
import QtMultimedia
import Elea

// One photo or video filling the window. Opening grows it out of its grid tile and closing
// shrinks it back; on photos the wheel or a pinch zooms in and dragging pans, videos play.
Item {
    id: root

    required property Timeline timeline
    readonly property Assets assets: timeline.assets
    // Index of its tile in the timeline.
    property int index: -1
    // The stack the tile stands for, to step through its photos, and the index of the one shown; -1 outside a stack.
    property StackAssets stack: StackAssets {}
    property int member: -1
    // Empty while another photo takes its place, so what is shown of it is read again even at the same index.
    property string key: ""
    readonly property Assets shown: member >= 0 ? stack : assets
    readonly property int shownIndex: key === "" ? -1 : member >= 0 ? member : index
    readonly property bool active: visible
    readonly property bool zoomed: zoom > 1.01
    property real zoom: 1
    // So that each pixel can be seen.
    readonly property real maxZoom: Math.max(6, detail.pixels.width / (root.Screen.devicePixelRatio * Math.max(target.width, 1)))
    // Whether the photo has been enlarged beyond the pixels of its picture, until it fits the window again. Immich gives
    // no more than that.
    property bool magnified: false
    readonly property bool lacking: onElea && !video && !albumOnly && zoomed && !originalShown && full.status === Image.Ready
                                    && photo.width * root.Screen.devicePixelRatio > full.implicitWidth * 1.05
    readonly property bool loadsDetail: detail.status === FullPicture.Status.Loading
    // What there is to say about its full size. That it cannot be had is said for a while.
    readonly property string detailNote: {
        if (loadsDetail)
            return qsTr("Loading full size")
        if (!missing.running)
            return ""
        return detail.status === FullPicture.Status.Offline
             ? qsTr("The full size is on your server, which can’t be reached right now. This is the preview.")
             : qsTr("The full size couldn’t be loaded. This is the preview.")
    }
    // A reload is when the count changes, so reading it ties the shape and the pictures to one: the photo may have been
    // turned or cropped elsewhere.
    readonly property real photoAspect: shown.count > 0 && shownIndex >= 0 ? shown.aspectRatio(shownIndex) : 1.5
    readonly property real aspect: originalShown ? before.aspect : shape
    // The aspect of the picture that is seen: after a reload the one before stays until the new one is there.
    property real shape: 1.5
    property bool reshaping: false
    readonly property bool video: shown.isVideo(shownIndex)
    readonly property bool live: shown.isLivePhoto(shownIndex) && !video
    // The videos whose light version plays although this computer can play the original, and those of them that play from
    // it as the user chose. Both are forgotten when the viewer closes.
    property list<string> withOriginal: []
    property list<string> fromOriginal: []
    readonly property bool offersOriginal: video && withOriginal.includes(key)
    readonly property bool playsOriginal: video && fromOriginal.includes(key)
    // The motion of a Live Photo is fetched only once it is asked for.
    property bool motionWanted: false
    // Somebody else shows it through the album, so it is in no library of the user.
    readonly property bool albumOnly: shown.count > 0 && shown.isAlbumOnly(shownIndex)
    readonly property bool savable: shown.count > 0 && shown.isSavable(shownIndex)
    // Shown instead when the photo leaves, such as to the trash: the next or the previous of its stack, then of the
    // timeline. Untyped: QML has no list of 64-bit keys.
    property var successors: []
    readonly property MediaPlayer player: mediaPlayer
    // The photo as it was before it was edited. Immich does not tell.
    property bool onElea: Library.backend === Library.Backend.Elea
    // Whether there is something to tell of the photo before it was edited.
    readonly property bool knowsOriginal: onElea && !video && !albumOnly
    readonly property alias original: before
    // It takes the place of the photo.
    property bool originalShown: false
    // Where the photo is, reaching beyond the viewer while it is zoomed in.
    readonly property rect photoRect: Qt.rect(frame.x + photo.x, frame.y + photo.y, photo.width, photo.height)
    // Whether the photo itself is seen, in its place: not on its way there or back, nor its motion or its original.
    readonly property bool settled: visible && !openAnimation.running && !closeAnimation.running && !originalShown
                                    && motionPlayer.playbackState !== MediaPlayer.PlayingState
    // Room kept free on the right, for the info panel.
    property real rightInset: 0
    // What the page shows over the photo reaches this far from the left and the top; badges keep clear of it.
    property point covered: Qt.point(0, 0)
    readonly property rect target: {
        const w = width - rightInset, h = height
        let fw = w, fh = w / aspect
        if (fh > h) {
            fh = h
            fw = h * aspect
        }
        return Qt.rect((w - fw) / 2, (h - fh) / 2, fw, fh)
    }

    visible: false

    function tileRect(i) {
        const r = timeline.tileRect(i)
        const p = timeline.mapToItem(root, r.x, r.y)
        return Qt.rect(p.x, p.y, r.width, r.height)
    }

    function sourceOf(size: string): string {
        return key !== "" && shown.count > 0 ? Library.imageSource(Number(key), size) : ""
    }

    // Shows a photo in place of its tile: the tile's own, or another of the stack it stands for.
    function place(tile, photo) {
        if (key !== String(photo))
            key = ""
        index = tile
        stack.open(assets, photo)
        member = stack.indexOfKey(photo)
        rememberSuccessors()
        timeline.hiddenIndex = tile
        timeline.selectedIndex = tile
        key = String(photo)
    }

    function takeShape() {
        reshaping = false
        if (shape === photoAspect)
            return
        shape = photoAspect
        if (originalShown)
            return
        resetZoom()
        snap()
    }

    function reshape() {
        if (reshaping && preview.status !== Image.Loading)
            takeShape()
    }

    // The tile a photo is behind: its own, or that of its stack; -1 when it is not shown any more.
    function tileOf(photo) {
        const own = assets.indexOfKey(photo)
        if (own >= 0)
            return own
        stack.open(assets, photo)
        for (let i = 0; i < stack.count; ++i) {
            const tile = assets.indexOfKey(stack.assetKey(i))
            if (tile >= 0)
                return tile
        }
        return -1
    }

    function show(i) {
        place(i, assets.assetKey(i))
        takeShape()
        resetZoom()
        const from = tileRect(i)
        frame.x = from.x
        frame.y = from.y
        frame.width = from.width
        frame.height = from.height
        visible = true
        closeAnimation.stop()
        openAnimation.restart()
    }

    function close() {
        if (!visible || closeAnimation.running)
            return
        before.peek.end()
        mediaPlayer.stop()
        motionPlayer.stop()
        resetZoom()
        timeline.reveal(index)
        const to = tileRect(index)
        closeX.to = to.x
        closeY.to = to.y
        closeW.to = to.width
        closeH.to = to.height
        openAnimation.stop()
        closeAnimation.restart()
    }

    function step(delta) {
        const next = Math.max(0, Math.min(assets.count - 1, index + delta))
        if (next === index)
            return
        place(next, assets.assetKey(next))
        takeShape()
        resetZoom()
        openAnimation.stop()
        snap()
    }

    function showMember(i) {
        if (i < 0 || i >= stack.count || i === member)
            return
        key = ""
        member = i
        rememberSuccessors()
        key = String(stack.assetKey(i))
        takeShape()
        resetZoom()
        openAnimation.stop()
        snap()
    }

    function rememberSuccessors() {
        const stacked = member >= 0 ? [stack.assetKey(member + 1), stack.assetKey(member - 1)] : []
        successors = [...stacked, assets.assetKey(index + 1), assets.assetKey(index - 1)].filter(photo => photo >= 0)
    }

    function playMotion() {
        if (!live)
            return
        if (motionWanted)
            motionPlayer.setPosition(0)
        motionWanted = true
        motionPlayer.play()
    }

    onLackingChanged: if (lacking) magnified = true
    onZoomedChanged: if (!zoomed) magnified = false
    onKeyChanged: {
        magnified = false
        mediaPlayer.nextAt = -1
        held.picture = null
        motionPlayer.stop()
        motionWanted = false
    }

    // Goes on from the same place in the original or the light version, below the last picture of the other.
    function playOriginal(wanted: bool) {
        if (!offersOriginal || wanted === playsOriginal)
            return
        const photo = key
        const change = () => {
            if (key !== photo)
                return
            mediaPlayer.leave(mediaPlayer.playbackState === MediaPlayer.PlayingState)
            fromOriginal = wanted ? [...fromOriginal, photo] : fromOriginal.filter(one => one !== photo)
        }
        const grabbed = mediaPlayer.drawn && frames.grabToImage(result => {
            held.picture = result
            change()
        })
        if (!grabbed)
            change()
    }

    function togglePlayback() {
        if (mediaPlayer.playbackState === MediaPlayer.PlayingState)
            mediaPlayer.pause()
        else
            mediaPlayer.play()
    }

    function snap() {
        frame.x = target.x
        frame.y = target.y
        frame.width = target.width
        frame.height = target.height
    }

    function resetZoom() {
        zoom = 1
        photo.x = 0
        photo.y = 0
    }

    // Shows the original in place of the edited photo or the other way round: the same part of it, as large, as far as
    // that has it. One that fits the window stays so.
    function switchPicture(toOriginal: bool) {
        if (toOriginal === originalShown)
            return
        const middle = Qt.point(target.x + target.width / 2, target.y + target.height / 2)
        const spot = Qt.point((middle.x - photoRect.x) / photoRect.width, (middle.y - photoRect.y) / photoRect.height)
        const there = toOriginal ? before.inOriginal(spot) : before.inEdited(spot)
        const share = before.shareAt(toOriginal ? spot : there)
        const wide = photoRect.width * (toOriginal ? 1 / share : share)
        const wasZoomed = zoomed
        originalShown = toOriginal
        if (openAnimation.running)
            openAnimation.complete()
        resetZoom()
        snap()
        if (!wasZoomed)
            return
        zoom = Math.max(1, wide / frame.width)
        photo.x = middle.x - frame.x - there.x * photo.width
        photo.y = middle.y - frame.y - there.y * photo.height
        clampPan()
    }

    // Zooms by factor keeping the point under (x, y) of the frame in place.
    function zoomAt(factor, x, y) {
        // The original of a small crop may be larger already.
        const next = Math.max(1, Math.min(Math.max(maxZoom, zoom), zoom * factor))
        const applied = next / zoom
        photo.x = x - (x - photo.x) * applied
        photo.y = y - (y - photo.y) * applied
        zoom = next
        clampPan()
    }

    // In close at a point of the frame, or back to the whole photo.
    function toggleZoom(x = frame.width / 2, y = frame.height / 2) {
        if (zoomed)
            resetZoom()
        else
            zoomAt(2.5, x, y)
    }

    function clampPan() {
        photo.x = Math.min(0, Math.max(frame.width - photo.width, photo.x))
        photo.y = Math.min(0, Math.max(frame.height - photo.height, photo.y))
    }

    function follow() {
        if (visible && !openAnimation.running && !closeAnimation.running) {
            snap()
            clampPan()
        }
    }

    onWidthChanged: follow()
    onHeightChanged: follow()
    onRightInsetChanged: follow()
    // A refresh replaces the assets; the photo stays open wherever it moved to.
    Connections {
        target: root.assets
        function onReset() {
            if (!root.visible)
                return
            const before = root.key
            for (const photo of [Number(before), ...root.successors]) {
                const tile = root.tileOf(photo)
                if (tile < 0)
                    continue
                root.place(tile, photo)
                if (root.key !== before) {
                    root.takeShape()
                    root.resetZoom()
                    root.snap()
                } else {
                    root.reshaping = true
                    // Only by then the picture has its new address.
                    Qt.callLater(root.reshape)
                }
                return
            }
            root.visible = false
            root.timeline.forceActiveFocus()
        }
    }

    Item {
        id: shade
        anchors.fill: parent
        opacity: 0

        Rectangle {
            anchors.fill: parent
            color: Theme.viewerBackground
        }

        Image {
            id: ambientSource
            visible: false
            source: root.sourceOf("first")
            retainWhileLoading: true
            sourceSize: Qt.size(24, 24)
            smooth: true
        }

        ShaderEffect {
            anchors.fill: parent
            visible: ambientSource.paintedWidth > 0
            property Item source: ambientSource
            property size itemSize: Qt.size(width, height)
            property real brightness: 0.42
            property real saturation: 0.9
            fragmentShader: "qrc:/shaders/ambient.frag.qsb"
        }
    }

    MediaPlayer {
        id: mediaPlayer

        // The first picture of the source is there.
        property bool drawn: false
        readonly property bool waiting: root.video && error === MediaPlayer.NoError
                                        && (!drawn || mediaStatus === MediaPlayer.StalledMedia)
        // Where the version that comes next goes on, and the one that loads, and whether it does by itself. Apart, since
        // the one before still says that it is loaded as it goes.
        property real nextAt: -1
        property real resumeAt: -1
        property bool resumePlaying: false

        function leave(playing: bool) {
            // It may not have got back to its place itself.
            nextAt = resumeAt >= 0 ? resumeAt : position
            resumePlaying = playing
        }

        source: root.visible && root.video ? Library.videoUrl(Number(root.key), root.playsOriginal) : ""
        videoOutput: frames
        audioOutput: AudioOutput {}
        onSourceChanged: {
            drawn = false
            resumeAt = nextAt
            nextAt = -1
            if (source.toString() !== "" && resumeAt < 0)
                play()
        }
        onMediaStatusChanged: {
            if (mediaStatus !== MediaPlayer.LoadedMedia || resumeAt < 0)
                return
            position = resumeAt
            resumeAt = -1
            if (resumePlaying)
                play()
            else
                pause()
        }
        onDrawnChanged: {
            if (!drawn)
                return
            held.picture = null
            if (!root.offersOriginal)
                Library.lookForOriginal(source)
        }
        onErrorOccurred: {
            if (!root.playsOriginal)
                return
            // The light version still plays.
            const photo = root.key
            leave(true)
            root.withOriginal = root.withOriginal.filter(one => one !== photo)
            root.fromOriginal = root.fromOriginal.filter(one => one !== photo)
        }
    }

    Connections {
        target: frames.videoSink
        enabled: !mediaPlayer.drawn
        function onVideoFrameChanged() {
            // Those of the version before still come while the next one loads.
            mediaPlayer.drawn = mediaPlayer.hasVideo && mediaPlayer.resumeAt < 0
                    && mediaPlayer.mediaStatus !== MediaPlayer.LoadingMedia
        }
    }

    Connections {
        target: Library
        function onOriginalFound(video: url) {
            if (root.video && video.toString() === mediaPlayer.source.toString())
                root.withOriginal = [...root.withOriginal, root.key]
        }
    }

    MediaPlayer {
        id: motionPlayer
        source: root.visible && root.motionWanted ? Library.liveVideoUrl(Number(root.key)) : ""
        videoOutput: motion
        audioOutput: AudioOutput {}
    }

    FullPicture {
        id: detail
        library: Library
        key: root.magnified ? Number(root.key) : -1
        version: root.sourceOf("full")
        shape: Qt.size(root.shape, 1)
        // About 200 megabytes, and a third of that for its smaller sizes.
        most: 50000000
        scalable: true
        onChanged: {
            if (status === FullPicture.Status.Offline || status === FullPicture.Status.Failed)
                missing.restart()
            else
                missing.stop()
        }
    }

    Timer {
        id: missing
        interval: 6000
    }

    Item {
        id: frame
        clip: true

        Item {
            id: photo
            width: frame.width * root.zoom
            height: frame.height * root.zoom

            Image {
                id: preview
                objectName: "preview"
                anchors.fill: parent
                // How far its shape is from that of the photo. It is another one while it stands in for a new crop.
                readonly property real off: implicitHeight > 0 ? Math.abs(implicitWidth / implicitHeight / root.shape - 1) : 0
                source: root.sourceOf("first")
                // An edited photo changes without a gap; another photo clears this first.
                retainWhileLoading: true
                fillMode: full.status === Image.Error && off > 0.02 ? Image.PreserveAspectFit : Image.PreserveAspectCrop
                onStatusChanged: root.reshape()
            }

            Image {
                id: full
                objectName: "full"
                property bool again: false
                anchors.fill: parent
                source: root.visible && !again ? root.sourceOf("full") : ""
                asynchronous: true
                fillMode: Image.PreserveAspectCrop
                opacity: status === Image.Ready ? 1 : 0
                Behavior on opacity { NumberAnimation { duration: 160 } }
            }

            PictureLayer {
                objectName: "detail"
                anchors.fill: parent
                visible: root.magnified
                picture: detail
                seen: Qt.rect(-photo.x, -photo.y, frame.width, frame.height)
            }

            Connections {
                target: Library
                function onProblemChanged() {
                    if (Library.problem !== Library.Problem.None || full.status !== Image.Error)
                        return
                    full.again = true
                    full.again = false
                }
            }

            OriginalPicture {
                id: before
                objectName: "original"
                anchors.fill: parent
                visible: root.originalShown
                photo: root.visible && root.knowsOriginal ? root.key : ""
                picture: before.photo !== "" ? root.sourceOf("full") : ""
                known: before.photo !== "" && root.shown.count > 0 ? Library.originals(Number(before.photo)) : undefined
                onReadyChanged: root.switchPicture(ready)
            }

            VideoOutput {
                id: frames
                anchors.fill: parent
                visible: root.video
                fillMode: VideoOutput.PreserveAspectCrop
                // The still stays until the first frame is there.
                opacity: mediaPlayer.drawn ? 1 : 0
            }

            // The last picture of one version of a video, until the other one shows its first.
            Image {
                id: held
                property var picture: null
                anchors.fill: parent
                visible: root.video && picture !== null
                source: visible ? picture.url : ""
            }

            VideoOutput {
                id: motion
                anchors.fill: parent
                visible: root.live
                fillMode: VideoOutput.PreserveAspectCrop
                // Fades in over the still and back to it when the motion ends.
                opacity: motionPlayer.playbackState === MediaPlayer.PlayingState && motionPlayer.position > 0 ? 1 : 0
                Behavior on opacity { NumberAnimation { duration: 220 } }
            }
        }

        AbstractButton {
            id: liveBadge
            x: Math.max(14, root.covered.x - frame.x)
            y: Math.max(14, root.covered.y - frame.y)
            visible: root.live && !root.zoomed && !openAnimation.running && !root.originalShown
            hoverEnabled: true
            padding: 5
            leftPadding: 7
            rightPadding: 9
            focusPolicy: Qt.NoFocus
            Accessible.name: qsTr("Play Live Photo")
            onHoveredChanged: if (hovered) root.playMotion()
            onClicked: root.playMotion()

            contentItem: Row {
                spacing: 4

                Image {
                    anchors.verticalCenter: parent.verticalCenter
                    width: 16
                    height: 16
                    source: Theme.icon("live")
                    sourceSize: Qt.size(16, 16)
                }
                AppLabel {
                    anchors.verticalCenter: parent.verticalCenter
                    text: qsTr("LIVE")
                    color: Theme.text
                    font.pixelSize: 11
                    font.weight: Font.Bold
                    font.letterSpacing: 0.6
                }
            }

            background: Rectangle {
                radius: height / 2
                color: Qt.rgba(0, 0, 0, liveBadge.hovered ? 0.5 : 0.32)
            }
        }

        AppBusyIndicator {
            anchors.centerIn: parent
            running: mediaPlayer.waiting && patience.isOver

            // Most videos are there before it would be more than a flicker.
            Timer {
                id: patience
                property bool isOver: false
                interval: 500
                running: mediaPlayer.waiting
                onRunningChanged: if (running) isOver = false
                onTriggered: isOver = true
            }
        }

        AppLabel {
            anchors.centerIn: parent
            width: Math.min(parent.width - 40, 360)
            visible: root.video && mediaPlayer.error !== MediaPlayer.NoError
            horizontalAlignment: Text.AlignHCenter
            wrapMode: Text.Wrap
            text: qsTr("This video can’t be played.")
            color: Theme.text
            style: Text.Raised
            styleColor: Qt.rgba(0, 0, 0, 0.5)
            font.pixelSize: 15
            font.weight: Font.Medium
        }

        WheelHandler {
            enabled: !root.video && !openAnimation.running && !closeAnimation.running
            acceptedDevices: PointerDevice.Mouse | PointerDevice.TouchPad
            onWheel: event => {
                const delta = event.pixelDelta.y !== 0 ? event.pixelDelta.y / 240 : event.angleDelta.y / 600
                root.zoomAt(Math.exp(delta), point.position.x, point.position.y)
            }
        }

        PinchHandler {
            target: null
            enabled: !root.video
            property real last: 1
            onActiveChanged: last = 1
            onActiveScaleChanged: {
                root.zoomAt(activeScale / last, centroid.position.x, centroid.position.y)
                last = activeScale
            }
        }

        DragHandler {
            target: null
            enabled: root.zoomed
            property point start
            onActiveChanged: start = Qt.point(photo.x, photo.y)
            onTranslationChanged: {
                photo.x = start.x + translation.x
                photo.y = start.y + translation.y
                root.clampPan()
            }
        }

        TapHandler {
            onTapped: if (root.video) root.togglePlayback()
            onDoubleTapped: (point) => {
                if (!root.video)
                    root.toggleZoom(point.position.x, point.position.y)
            }
        }
    }

    ParallelAnimation {
        id: openAnimation
        readonly property int duration: 420
        // The window or the inset may have changed while it ran.
        onFinished: root.follow()
        NumberAnimation { target: frame; property: "x"; to: root.target.x; duration: openAnimation.duration; easing.type: Easing.OutQuint }
        NumberAnimation { target: frame; property: "y"; to: root.target.y; duration: openAnimation.duration; easing.type: Easing.OutQuint }
        NumberAnimation { target: frame; property: "width"; to: root.target.width; duration: openAnimation.duration; easing.type: Easing.OutQuint }
        NumberAnimation { target: frame; property: "height"; to: root.target.height; duration: openAnimation.duration; easing.type: Easing.OutQuint }
        NumberAnimation { target: shade; property: "opacity"; to: 1; duration: 260 }
    }

    SequentialAnimation {
        id: closeAnimation
        readonly property int duration: 360
        ParallelAnimation {
            NumberAnimation { id: closeX; target: frame; property: "x"; duration: closeAnimation.duration; easing.type: Easing.OutQuart }
            NumberAnimation { id: closeY; target: frame; property: "y"; duration: closeAnimation.duration; easing.type: Easing.OutQuart }
            NumberAnimation { id: closeW; target: frame; property: "width"; duration: closeAnimation.duration; easing.type: Easing.OutQuart }
            NumberAnimation { id: closeH; target: frame; property: "height"; duration: closeAnimation.duration; easing.type: Easing.OutQuart }
            NumberAnimation { target: shade; property: "opacity"; to: 0; duration: 280 }
        }
        ScriptAction {
            script: {
                root.visible = false
                root.withOriginal = []
                root.fromOriginal = []
                root.timeline.hiddenIndex = -1
                root.timeline.forceActiveFocus()
            }
        }
    }
}
