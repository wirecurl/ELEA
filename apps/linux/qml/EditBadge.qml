import QtQuick
import QtQuick.Controls.Basic
import Elea

// Says that a photo is edited, or why it does not show its edit. It switches to the original, or shows it while held.
Item {
    id: root

    required property AssetInfo info
    required property OriginalPicture original
    property string key
    // Drawn here or by the server, or it came with an edit.
    readonly property bool edited: root.original.exists && (root.info.edit === AssetInfo.NoEdit || root.info.editShown)
    readonly property bool pending: root.info.edit === AssetInfo.Pending && !root.info.editShown
    readonly property bool failed: root.info.edit === AssetInfo.NotDrawn
    readonly property bool needed: root.edited || root.pending || root.failed
    readonly property Item part: failed || pending ? notice : button

    implicitWidth: root.part.implicitWidth
    implicitHeight: 32

    PeekButton {
        id: button
        height: parent.height
        visible: root.edited && !root.failed
        peek: root.original.peek
        key: root.key
        label: qsTr("Show the original")
        iconName: "edit"
        icon.width: 15
        icon.height: 15
        leftPadding: 10
        rightPadding: 12
        spacing: 6
        text: qsTr("Edited")
        font.pixelSize: 12
        font.weight: Font.DemiBold
        fill: root.original.peek.on ? Theme.accent : Qt.rgba(0, 0, 0, 0.45)
        hoverFill: root.original.peek.on ? Qt.lighter(Theme.accent, 1.15) : Qt.rgba(0, 0, 0, 0.62)
        Accessible.name: qsTr("Edited: show the original")
    }

    Rectangle {
        id: notice
        implicitWidth: row.implicitWidth + 22
        height: parent.height
        radius: height / 2
        visible: root.failed || root.pending
        color: Qt.rgba(0, 0, 0, 0.45)

        Row {
            id: row
            anchors.centerIn: parent
            spacing: 6

            BusyIndicator {
                anchors.verticalCenter: parent.verticalCenter
                width: 16
                height: 16
                padding: 0
                running: root.pending && root.visible
                visible: root.pending
            }
            Image {
                anchors.verticalCenter: parent.verticalCenter
                visible: root.failed
                source: Theme.icon("warning")
                sourceSize: Qt.size(16, 16)
            }
            Label {
                anchors.verticalCenter: parent.verticalCenter
                text: root.failed ? qsTr("Edit could not be drawn") : qsTr("Edit is being drawn")
                color: Theme.text
                font.pixelSize: 12
                font.weight: Font.DemiBold
            }
        }
    }
}
