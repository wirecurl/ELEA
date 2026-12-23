import QtQuick
import QtQuick.Controls.Basic
import Elea

// Says over a photo which picture of it shows; nothing without a text.
Rectangle {
    id: root

    property string text
    property bool busy: false
    property real maximumWidth: 480

    onTextChanged: if (root.text !== "") root.Accessible.announce(root.text)

    width: Math.min(row.implicitWidth, root.maximumWidth - 32) + 32
    height: row.height + 18
    radius: Math.min(height / 2, 20)
    color: Qt.rgba(0, 0, 0, 0.72)
    border.width: 1
    border.color: Theme.surfaceBorder
    visible: root.text !== ""
    Accessible.role: Accessible.StaticText
    Accessible.name: root.text

    Row {
        id: row
        anchors.centerIn: parent
        spacing: 8

        BusyIndicator {
            id: spinner
            anchors.verticalCenter: parent.verticalCenter
            width: 20
            height: 20
            padding: 0
            running: root.busy
            visible: running
        }
        Label {
            anchors.verticalCenter: parent.verticalCenter
            width: Math.min(implicitWidth, root.maximumWidth - 32 - (spinner.visible ? spinner.width + row.spacing : 0))
            text: root.text
            wrapMode: Text.Wrap
            horizontalAlignment: Text.AlignHCenter
            color: Theme.text
            font.pixelSize: 14
            font.weight: Font.DemiBold
        }
    }
}
