pragma ComponentBehavior: Bound
import QtQuick
import QtQuick.Controls.Basic
import QtMultimedia
import Elea

// Play, pause, seek and mute for the video in the viewer, and the choice of its original, on a frosted bar.
Frost {
    id: root

    required property MediaPlayer player
    readonly property bool playing: player.playbackState === MediaPlayer.PlayingState
    // It plays from a light version that stands in for the original, which can be chosen instead.
    required property bool offersOriginal
    required property bool playsOriginal
    readonly property alias choosing: menu.visible

    readonly property list<var> qualities: [
        { value: false, label: qsTr("Light version") },
        { value: true, label: qsTr("Original quality") }
    ]

    signal qualityChosen(original: bool)

    function clock(ms) {
        const seconds = Math.max(0, Math.round(ms / 1000))
        const minutes = Math.floor(seconds / 60)
        const rest = String(seconds % 60).padStart(2, "0")
        return minutes >= 60 ? Math.floor(minutes / 60) + ":" + String(minutes % 60).padStart(2, "0") + ":" + rest
                             : minutes + ":" + rest
    }

    height: 52

    Row {
        anchors.fill: parent
        anchors.leftMargin: 6
        anchors.rightMargin: 6
        spacing: 8

        IconButton {
            anchors.verticalCenter: parent.verticalCenter
            iconName: root.playing ? "pause" : "play"
            tip: root.playing ? qsTr("Pause") : qsTr("Play")
            onClicked: root.playing ? root.player.pause() : root.player.play()
        }

        AppLabel {
            id: elapsed
            anchors.verticalCenter: parent.verticalCenter
            width: 44
            horizontalAlignment: Text.AlignRight
            text: root.clock(seek.pressed ? seek.value : root.player.position)
            color: Theme.text
            font.pixelSize: 12
            font.features: { "tnum": 1 }
        }

        AppSlider {
            id: seek
            anchors.verticalCenter: parent.verticalCenter
            width: parent.width - x - remaining.width - mute.width - 2 * parent.spacing
                   - (more.visible ? more.width + parent.spacing : 0)
            from: 0
            to: Math.max(1, root.player.duration)
            value: root.player.position
            enabled: root.player.seekable
            focusPolicy: Qt.NoFocus
            onMoved: root.player.position = value
            Accessible.name: qsTr("Position")
        }

        AppLabel {
            id: remaining
            anchors.verticalCenter: parent.verticalCenter
            width: 50
            text: "−" + root.clock(root.player.duration - (seek.pressed ? seek.value : root.player.position))
            color: Theme.secondaryText
            font.pixelSize: 12
            font.features: { "tnum": 1 }
        }

        IconButton {
            id: mute
            anchors.verticalCenter: parent.verticalCenter
            iconName: root.player.audioOutput.muted ? "muted" : "sound"
            tip: root.player.audioOutput.muted ? qsTr("Unmute") : qsTr("Mute")
            onClicked: root.player.audioOutput.muted = !root.player.audioOutput.muted
        }

        IconButton {
            id: more
            objectName: "quality"
            anchors.verticalCenter: parent.verticalCenter
            visible: root.offersOriginal
            iconName: "more"
            tip: qsTr("Quality")
            Accessible.description: root.qualities.find(quality => quality.value === root.playsOriginal).label
            ToolTip.visible: hovered && !menu.visible
            onClicked: menu.open()

            AppMenu {
                id: menu
                objectName: "qualityMenu"
                x: more.width - width
                y: -height - 10

                Repeater {
                    model: root.qualities

                    AppMenuItem {
                        required property var modelData
                        text: modelData.label
                        tickable: true
                        ticked: root.playsOriginal === modelData.value
                        onTriggered: root.qualityChosen(modelData.value)
                    }
                }
            }
        }
    }
}
