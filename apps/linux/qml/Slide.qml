pragma ComponentBehavior: Bound
import QtQuick
import QtMultimedia
import Elea

// One photo or video of a slideshow, as large as it fits. It is there before its turn, below what shows, so that its
// picture is on the graphics card by then. A video plays to its end and a Live Photo moves once; while there is no video
// to play, it is a still.
Item {
    id: root

    required property real photo
    required property string source
    required property bool video
    required property bool live
    // Its video is loaded, as it shows or comes next.
    property bool prepared: false
    property bool isShown: false
    property int turn: 0
    property bool playing: false
    property bool muted: false
    // Nothing moves by itself: it is there at once, and a Live Photo stays a still.
    property bool calm: false
    // In pixels: that of the screen, as the window grows while the first picture loads.
    property size screenSize: Qt.size(0, 0)
    // Its video is not over yet, and nothing keeps it from going on.
    readonly property bool moving: isShown && motion.shown !== null && motion.shown.ready && !motion.shown.over
    // How far it has come in over the slide before.
    property real arrival: 1

    signal arrived(there: bool)
    // It covers the slide before.
    signal covering()
    signal ended()

    opacity: isShown ? arrival : 1
    onIsShownChanged: {
        fade.stop()
        arrival = 1
        if (!isShown)
            return
        if (calm) {
            covering()
        } else {
            arrival = 0
            fade.start()
        }
    }

    NumberAnimation {
        id: fade
        target: root
        property: "arrival"
        from: 0
        to: 1
        duration: 600
        onFinished: root.covering()
    }

    Image {
        id: picture
        anchors.fill: parent
        source: root.source
        sourceSize: root.screenSize
        fillMode: Image.PreserveAspectFit
        asynchronous: true
        retainWhileLoading: true
        // Those that showed are not kept in memory.
        cache: false
        onStatusChanged: {
            if (status === Image.Ready || status === Image.Error)
                root.arrived(status === Image.Ready)
        }
    }

    // Beside the picture and not below it, so that every pixel fades in once.
    component Bar: Rectangle {
        color: Theme.viewerBackground
    }
    Bar { width: (root.width - picture.paintedWidth) / 2; height: root.height }
    Bar { x: root.width - width; width: (root.width - picture.paintedWidth) / 2; height: root.height }
    Bar { x: (root.width - width) / 2; width: picture.paintedWidth; height: (root.height - picture.paintedHeight) / 2 }
    Bar {
        x: (root.width - width) / 2
        y: root.height - height
        width: picture.paintedWidth
        height: (root.height - picture.paintedHeight) / 2
    }

    component Clip: Item {
        id: self
        readonly property bool ready: player.hasVideo && player.error === MediaPlayer.NoError
                                      && ![MediaPlayer.NoMedia, MediaPlayer.LoadingMedia, MediaPlayer.StalledMedia].includes(player.mediaStatus)
        // It came to its end or cannot go on since it was last started.
        property bool over: false
        readonly property bool runs: root.isShown && root.playing && !over

        function restart() {
            over = false
            player.seek(0)
        }

        onRunsChanged: runs ? player.start() : player.halt()
        Component.onCompleted: {
            // As it is by now; a trim meanwhile does not break in on it.
            if (root.video)
                player.extent = Library.videoExtent(root.photo)
            player.source = root.video ? Library.videoUrl(root.photo, false, player.extent) : Library.liveVideoUrl(root.photo)
            if (runs)
                player.start()
        }

        PartPlayer {
            id: player
            videoOutput: frames
            audioOutput: AudioOutput { muted: root.muted || !root.video }
            onEnded: {
                self.over = true
                if (root.video && root.isShown)
                    root.ended()
            }
        }

        VideoOutput {
            id: frames
            anchors.fill: parent
            fillMode: VideoOutput.PreserveAspectFit
            // The still stays until the first frame is there. A Live Photo goes back to it, a video stays at its end.
            opacity: player.hasVideo && player.place > 0 && (root.video || !self.over) ? 1 : 0
            Behavior on opacity { NumberAnimation { duration: root.calm ? 0 : Theme.fast } }
        }
    }

    Loader {
        id: motion
        readonly property Clip shown: item as Clip
        anchors.fill: parent
        active: root.prepared && (root.video || (root.live && !root.calm))
        sourceComponent: Clip {}
    }

    onTurnChanged: if (isShown && motion.shown) motion.shown.restart()
}
