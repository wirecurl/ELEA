pragma ComponentBehavior: Bound
import QtQuick
import QtMultimedia
import Elea

// Plays what shows of a video. Until the server has made the part of a trimmed one, it gets all of it and keeps to the
// part itself. Use start(), halt() and seek() instead of what the player has.
MediaPlayer {
    id: root

    property videoExtent extent
    // On the clock of the player.
    readonly property real ends: extent.ends < 0 ? duration : duration > 0 ? Math.min(extent.ends, duration) : extent.ends
    // How long what shows is, and how far it has come in it.
    readonly property real length: Math.max(0, ends - extent.begins)
    readonly property real place: Math.max(0, Math.min(length, position - extent.begins))

    // Whether the source is there and at the place where it begins. Until then it says things of the one before.
    property bool loaded: false
    // Whether it plays, or is to once it is loaded.
    readonly property bool wantsToPlay: loaded ? playing : resumePlaying
    // Where in the whole video the version that comes next goes on, and the one that loads.
    property real nextAt: -1
    property real resumeAt: -1
    property bool resumePlaying: false

    signal ended()

    // From the beginning again where it has ended.
    function start() {
        resumePlaying = true
        if (!loaded)
            return
        if (extent.ends >= 0 && (position < extent.begins || position >= ends - 1))
            position = extent.begins
        play()
    }

    function halt() {
        resumePlaying = false
        if (loaded)
            pause()
    }

    function seek(to: real) {
        if (loaded)
            position = extent.begins + Math.max(0, Math.min(length, to))
    }

    // Another version of the video comes next and goes on at the same picture, or from the beginning where that shows
    // no more. To be called before the extent changes.
    function leave() {
        resumePlaying = wantsToPlay
        nextAt = loaded ? extent.offset + position : resumeAt >= 0 ? resumeAt : extent.offset + extent.begins
    }

    onSourceChanged: {
        loaded = false
        resumeAt = nextAt
        nextAt = -1
    }
    onMediaStatusChanged: {
        if (loaded && mediaStatus === MediaPlayer.EndOfMedia)
            ended()
        if (loaded || mediaStatus !== MediaPlayer.LoadedMedia)
            return
        const at = resumeAt - extent.offset
        const begin = resumeAt >= 0 && at >= extent.begins && at <= ends ? at : extent.begins
        if (begin > 0)
            position = begin
        loaded = true
        if (resumePlaying)
            play()
        else
            pause()
    }

    // The player tells its position only now and then.
    readonly property Timer end: Timer {
        interval: Math.max(1, root.ends - root.position)
        running: root.playing && root.extent.ends >= 0 && root.loaded
        onTriggered: {
            // It may have waited for the server meanwhile.
            if (root.position < root.ends - 250) {
                restart()
                return
            }
            root.pause()
            root.position = Math.max(root.extent.begins, root.ends - 1)
            root.ended()
        }
    }
}
