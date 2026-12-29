pragma ComponentBehavior: Bound
import QtQuick
import QtQuick.Controls.Basic
import QtQuick.Layouts
import QtMultimedia
import Elea

// Chooses which part of a video is shown, on the whole window. The file stays as it is.
FocusScope {
    id: root

    property alias draft: part
    readonly property bool ready: part.key >= 0 && part.whole > 0
    // In the place of nothing else, beside the video.
    property bool historyShown: false
    // Where the video is, in milliseconds of the whole.
    property real place: 0
    // Where it goes once the picture on the way is there: a player that is always sent on never shows one.
    property real next: -1
    property bool seeking: false

    signal closed()
    // Undo is what Library.undoTrim() takes; empty when there is nothing to undo.
    signal saved(string text, string undo)

    function open(key: real) {
        part.open(key)
        place = part.start
        if (!root.ready)
            return
        // Each player needs an address of its own.
        playback.source = Library.videoUrl(key, false, part.extent)
        strip.video = Library.videoUrl(key, false, part.extent)
    }

    // Closes unless something would be lost, which is asked about then.
    function leave() {
        if (part.unsaved)
            discardDialog.open()
        else
            root.closed()
    }

    function save() {
        if (!root.ready)
            return
        const done = part.save()
        // Otherwise the library told what is wrong, and nothing is lost.
        if (done === undefined)
            return
        if (done.count > 0)
            root.saved(part.showsWhole ? qsTr("All of the video shows again.") : qsTr("Video trimmed. The original stays as it is."), done.undo)
        root.closed()
    }

    function goTo(at: real) {
        playback.halt()
        place = at
        next = at
        if (!seeking)
            seek()
    }

    function seek() {
        // Of the end the last picture that is still in the video.
        const at = Math.max(0, Math.min(next, part.whole - 1))
        next = -1
        if (!playback.loaded || at === playback.position)
            return
        seeking = true
        patience.restart()
        playback.position = at
    }

    function arrive() {
        seeking = false
        patience.stop()
        if (next >= 0)
            seek()
    }

    function toggle() {
        if (playback.playing)
            playback.halt()
        else
            playback.start()
    }

    function startHere() {
        part.setStart(root.place)
    }

    function endHere() {
        part.setEnd(root.place)
    }

    // By a key, which goes on in what it opened.
    function toggleHistory() {
        root.historyShown = !root.historyShown
        if (root.historyShown)
            history.forceActiveFocus(Qt.TabFocusReason)
        else
            canvas.forceActiveFocus()
    }

    // Whether the key did something.
    function take(event: var): bool {
        const plain = !(event.modifiers & (Qt.ControlModifier | Qt.AltModifier | Qt.MetaModifier))
        const shift = Boolean(event.modifiers & Qt.ShiftModifier)
        if (event.key === Qt.Key_Escape)
            root.leave()
        else if (!root.ready)
            return false
        else if (event.matches(StandardKey.Undo))
            part.undo()
        else if (event.matches(StandardKey.Redo) || (event.modifiers === Qt.ControlModifier && event.key === Qt.Key_Y))
            part.redo()
        else if (event.matches(StandardKey.Save))
            root.save()
        else if (!plain)
            return false
        else if (event.key === Qt.Key_Left || event.key === Qt.Key_Right) {
            const by = (event.key === Qt.Key_Right ? 1 : -1) * (shift ? strip.largeStep : strip.step)
            root.goTo(Math.max(0, Math.min(part.whole, root.place + by)))
        } else if (shift)
            return false
        else if (event.key === Qt.Key_Space)
            root.toggle()
        else if (event.key === Qt.Key_I)
            root.startHere()
        else if (event.key === Qt.Key_O)
            root.endHere()
        else if (event.key === Qt.Key_H)
            root.toggleHistory()
        else
            return false
        return true
    }

    focus: true
    // Nothing else is done to the library meanwhile, whichever part has the focus.
    Keys.onShortcutOverride: event => event.accepted = true
    Keys.onPressed: event => event.accepted = root.take(event)

    TrimDraft {
        id: part
        objectName: "draft"

        property real lastStart: 0
        property real lastEnd: 0

        library: Library
        onOpened: {
            lastStart = start
            lastEnd = end
        }
        // Shows the picture at the end that moved.
        onChanged: {
            const moved = start !== lastStart ? start : end !== lastEnd ? end : -1
            lastStart = start
            lastEnd = end
            if (moved >= 0)
                root.goTo(moved)
        }
    }

    PartPlayer {
        id: playback
        objectName: "player"
        extent: part.extent
        videoOutput: frames
        audioOutput: AudioOutput {}
        onPositionChanged: if (playing) root.place = position
        onEnded: root.place = part.end
        // It may have been told to go elsewhere before it was there.
        onLoadedChanged: if (loaded && root.next >= 0) root.seek()
    }

    Connections {
        target: frames.videoSink
        function onVideoFrameChanged() {
            if (root.seeking)
                root.arrive()
        }
    }

    // Some places have no picture of their own.
    Timer {
        id: patience
        interval: 700
        onTriggered: root.arrive()
    }

    // Nothing below takes the pointer.
    MouseArea {
        anchors.fill: parent
        hoverEnabled: true
        acceptedButtons: Qt.AllButtons
        onPressed: canvas.forceActiveFocus()
        onWheel: {}
    }

    Rectangle {
        anchors.fill: parent
        color: Theme.surface
    }

    // Only tell how the keys of take() are called.
    Shortcut { id: undoKey; enabled: false; sequence: "Ctrl+Z" }
    Shortcut { id: redoKey; enabled: false; sequence: "Ctrl+Shift+Z" }
    Shortcut { id: saveKey; enabled: false; sequence: "Ctrl+S" }
    Shortcut { id: playKey; enabled: false; sequence: "Space" }
    Shortcut { id: startKey; enabled: false; sequence: "I" }
    Shortcut { id: endKey; enabled: false; sequence: "O" }
    Shortcut { id: historyKey; enabled: false; sequence: "H" }

    component Tool: IconButton {
        implicitHeight: 44
        enabled: root.ready
    }

    RowLayout {
        id: header
        x: 16
        width: parent.width - 32
        height: Theme.headerHeight
        spacing: 4

        IconButton {
            objectName: "cancel"
            implicitHeight: 44
            iconName: "close"
            tip: qsTr("Cancel")
            onClicked: root.leave()
        }
        AppLabel {
            Layout.fillWidth: true
            text: qsTr("Trim video")
            horizontalAlignment: Text.AlignHCenter
            elide: Text.ElideRight
            color: Theme.text
            font.pixelSize: 17
            font.weight: Font.Bold
        }
        Tool {
            objectName: "undo"
            enabled: root.ready && part.canUndo
            iconName: "undo"
            tip: qsTr("Undo (%1)").arg(undoKey.nativeText)
            onClicked: part.undo()
        }
        Tool {
            objectName: "redo"
            enabled: root.ready && part.canRedo
            iconName: "redo"
            tip: qsTr("Redo (%1)").arg(redoKey.nativeText)
            onClicked: part.redo()
        }
        Tool {
            id: moreButton
            objectName: "more"
            iconName: "more"
            tip: qsTr("More")
            ToolTip.visible: hovered && !moreMenu.visible
            onClicked: moreMenu.open()

            AppMenu {
                id: moreMenu
                objectName: "moreMenu"
                x: moreButton.width - width
                y: moreButton.height + 6

                AppMenuItem {
                    objectName: "showHistory"
                    iconName: "history"
                    text: root.historyShown ? qsTr("Hide the history") : qsTr("Show the history")
                    hint: historyKey.nativeText
                    onTriggered: root.historyShown = !root.historyShown
                }
                AppMenuSeparator {}
                AppMenuItem {
                    objectName: "showWhole"
                    enabled: !part.showsWhole
                    iconName: "reset"
                    text: qsTr("Show the whole video")
                    onTriggered: part.showWhole()
                }
            }
        }
        MainButton {
            objectName: "save"
            Layout.leftMargin: 8
            text: qsTr("Save")
            tip: qsTr("Save (%1)").arg(saveKey.nativeText)
            enabled: root.ready
            onClicked: root.save()
        }
    }

    Rectangle {
        id: canvas
        objectName: "canvas"
        anchors.left: parent.left
        anchors.right: history.left
        anchors.top: header.bottom
        anchors.bottom: controls.top
        color: Theme.viewerBackground
        clip: true

        VideoOutput {
            id: frames
            anchors.fill: parent
            anchors.margins: 8
            fillMode: VideoOutput.PreserveAspectFit
        }
        TapHandler { onTapped: root.toggle() }

        AppBusyIndicator {
            anchors.centerIn: parent
            running: root.ready && !playback.loaded && playback.error === MediaPlayer.NoError
        }
        AppLabel {
            objectName: "problem"
            anchors.centerIn: parent
            width: Math.min(420, parent.width - 48)
            visible: text !== ""
            text: part.key >= 0 && !root.ready
                  ? qsTr("The server does not know how long this video is, so it cannot be trimmed.")
                  : playback.error !== MediaPlayer.NoError ? qsTr("This video can’t be played.") : ""
            wrapMode: Text.Wrap
            horizontalAlignment: Text.AlignHCenter
            color: Theme.secondaryText
            font.pixelSize: 15
        }
    }

    ColumnLayout {
        id: controls
        anchors.left: parent.left
        anchors.right: history.left
        anchors.bottom: parent.bottom
        anchors.leftMargin: 24
        anchors.rightMargin: 24
        anchors.bottomMargin: 16
        visible: root.ready
        spacing: 10

        TrimStrip {
            id: strip
            objectName: "strip"
            Layout.fillWidth: true
            Layout.topMargin: 16
            draft: part
            video: ""
            place: root.place
            onSought: at => root.goTo(at)
        }
        RowLayout {
            Layout.fillWidth: true
            spacing: 4

            Tool {
                objectName: "play"
                iconName: playback.playing ? "pause" : "play"
                tip: (playback.playing ? qsTr("Pause (%1)") : qsTr("Play (%1)")).arg(playKey.nativeText)
                onClicked: root.toggle()
            }
            Tool {
                objectName: "startHere"
                iconName: "start-here"
                tip: qsTr("Start here (%1)").arg(startKey.nativeText)
                onClicked: root.startHere()
            }
            Tool {
                objectName: "endHere"
                iconName: "end-here"
                tip: qsTr("End here (%1)").arg(endKey.nativeText)
                onClicked: root.endHere()
            }
            AppLabel {
                objectName: "kept"
                Layout.fillWidth: true
                text: qsTr("%1 – %2").arg(part.placeText(part.start)).arg(part.placeText(part.end))
                horizontalAlignment: Text.AlignRight
                elide: Text.ElideRight
                color: Theme.text
                font.pixelSize: 14
                font.features: { "tnum": 1 }
            }
            AppLabel {
                objectName: "length"
                text: "·  " + qsTr("%1 of %2").arg(part.placeText(part.end - part.start)).arg(part.placeText(part.whole))
                color: Theme.secondaryText
                font.pixelSize: 14
                font.features: { "tnum": 1 }
            }
        }
        AppLabel {
            objectName: "delay"
            Layout.fillWidth: true
            // Keeps its line, so that the strip stays under the pointer when the first change empties it.
            text: part.delay > 0 ? part.delayText(part.delay) : ""
            wrapMode: Text.Wrap
            color: Theme.secondaryText
            font.pixelSize: 12
        }
    }

    HistoryPanel {
        id: history
        objectName: "historyPanel"
        anchors.top: header.bottom
        anchors.bottom: parent.bottom
        anchors.right: parent.right
        width: visible ? 340 : 0
        visible: root.historyShown
        enabled: root.ready
        pictured: false
        past: TrimHistory {
            objectName: "history"
            library: Library
            draft: part
            active: root.historyShown
        }
        onClosed: root.historyShown = false
    }

    ConfirmDialog {
        id: discardDialog
        objectName: "discardDialog"
        title: qsTr("Discard your changes?")
        text: qsTr("The changes since you opened the editor are not saved.")
        acceptText: qsTr("Discard")
        destructive: true
        onAccepted: root.closed()
        onClosed: root.forceActiveFocus()
    }
}
