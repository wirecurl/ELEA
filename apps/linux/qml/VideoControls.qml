import QtQuick
import QtQuick.Controls.Basic
import QtMultimedia
import Elea

// Play, pause, seek and mute for the video in the viewer, on a frosted bar.
Frost {
    id: root

    required property MediaPlayer player
    readonly property bool playing: player.playbackState === MediaPlayer.PlayingState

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

        Label {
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
            from: 0
            to: Math.max(1, root.player.duration)
            value: root.player.position
            enabled: root.player.seekable
            focusPolicy: Qt.NoFocus
            onMoved: root.player.position = value
            Accessible.name: qsTr("Position")
        }

        Label {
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
    }
}
