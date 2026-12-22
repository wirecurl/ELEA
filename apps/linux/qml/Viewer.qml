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
    property int index: -1
    readonly property bool active: visible
    readonly property bool zoomed: zoom > 1.01
    property real zoom: 1
    readonly property real maxZoom: 6
    readonly property real aspect: index >= 0 ? assets.aspectRatio(index) : 1.5
    readonly property string key: index >= 0 ? String(assets.assetKey(index)) : ""
    readonly property bool video: index >= 0 && assets.isVideo(index)
    readonly property bool live: index >= 0 && !video && assets.isLivePhoto(index)
    // The motion of a Live Photo is fetched only once it is asked for.
    property bool motionWanted: false
    // Shown instead when the photo leaves, such as to the trash: the one after it, or the one before
    // the last.
    property real neighbourKey: -1
    readonly property MediaPlayer player: mediaPlayer
    // Room kept free on the right, for the info panel.
    property real rightInset: 0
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

    function show(i) {
        index = i
        rememberNeighbour()
        resetZoom()
        const from = tileRect(i)
        frame.x = from.x
        frame.y = from.y
        frame.width = from.width
        frame.height = from.height
        timeline.hiddenIndex = i
        timeline.selectedIndex = i
        visible = true
        closeAnimation.stop()
        openAnimation.restart()
    }

    function close() {
        if (!visible || closeAnimation.running)
            return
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
        index = next
        rememberNeighbour()
        resetZoom()
        timeline.hiddenIndex = next
        timeline.selectedIndex = next
        openAnimation.stop()
        snap()
    }

    function rememberNeighbour() {
        neighbourKey = assets.assetKey(index + 1 < assets.count ? index + 1 : index - 1)
    }

    function playMotion() {
        if (!live)
            return
        if (motionWanted)
            motionPlayer.setPosition(0)
        motionWanted = true
        motionPlayer.play()
    }

    onIndexChanged: {
        motionPlayer.stop()
        motionWanted = false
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

    // Zooms by factor keeping the point under (x, y) of the frame in place.
    function zoomAt(factor, x, y) {
        const next = Math.max(1, Math.min(maxZoom, zoom * factor))
        const applied = next / zoom
        photo.x = x - (x - photo.x) * applied
        photo.y = y - (y - photo.y) * applied
        zoom = next
        clampPan()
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
            const moved = root.assets.indexOfKey(Number(root.key))
            if (moved >= 0) {
                root.index = moved
                root.timeline.hiddenIndex = moved
                root.rememberNeighbour()
                return
            }
            const neighbour = root.assets.indexOfKey(root.neighbourKey)
            if (neighbour < 0) {
                root.visible = false
                root.timeline.forceActiveFocus()
                return
            }
            // Through -1, so that what depends on the index follows even where the neighbour took
            // the same index.
            root.index = -1
            root.index = neighbour
            root.rememberNeighbour()
            root.resetZoom()
            root.timeline.hiddenIndex = neighbour
            root.timeline.selectedIndex = neighbour
            root.snap()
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
            source: root.key !== "" ? "image://asset/" + root.key + "/small" : ""
            sourceSize: Qt.size(24, 24)
            smooth: true
        }

        ShaderEffect {
            anchors.fill: parent
            visible: ambientSource.status === Image.Ready
            property Item source: ambientSource
            property size itemSize: Qt.size(width, height)
            property real brightness: 0.42
            property real saturation: 0.9
            fragmentShader: "qrc:/shaders/ambient.frag.qsb"
        }
    }

    MediaPlayer {
        id: mediaPlayer
        source: root.visible && root.video ? Library.videoUrl(root.assets.assetKey(root.index)) : ""
        videoOutput: frames
        audioOutput: AudioOutput {}
        onSourceChanged: if (source.toString() !== "") play()
    }

    MediaPlayer {
        id: motionPlayer
        source: root.visible && root.motionWanted ? Library.liveVideoUrl(root.assets.assetKey(root.index)) : ""
        videoOutput: motion
        audioOutput: AudioOutput {}
    }

    Item {
        id: frame
        clip: true

        Item {
            id: photo
            width: frame.width * root.zoom
            height: frame.height * root.zoom

            Image {
                anchors.fill: parent
                source: root.key !== "" ? "image://asset/" + root.key + "/regular" : ""
                fillMode: Image.PreserveAspectCrop
            }

            Image {
                anchors.fill: parent
                source: root.visible && root.key !== "" ? "image://asset/" + root.key + "/full" : ""
                asynchronous: true
                fillMode: Image.PreserveAspectCrop
                opacity: status === Image.Ready ? 1 : 0
                Behavior on opacity { NumberAnimation { duration: 160 } }
            }

            VideoOutput {
                id: frames
                anchors.fill: parent
                visible: root.video
                fillMode: VideoOutput.PreserveAspectCrop
                // The still stays until the first frame is there.
                opacity: mediaPlayer.hasVideo && mediaPlayer.position > 0 ? 1 : 0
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
            x: 14
            y: 14
            visible: root.live && !root.zoomed && !openAnimation.running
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
                Label {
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

        BusyIndicator {
            anchors.centerIn: parent
            running: root.video && (mediaPlayer.mediaStatus === MediaPlayer.LoadingMedia
                                    || mediaPlayer.mediaStatus === MediaPlayer.StalledMedia)
        }

        Label {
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
                if (root.video)
                    return
                if (root.zoomed)
                    root.resetZoom()
                else
                    root.zoomAt(2.5, point.position.x, point.position.y)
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
                root.timeline.hiddenIndex = -1
                root.timeline.forceActiveFocus()
            }
        }
    }
}
