import QtQuick
import Elea

// Who sent a batch of files, where they go and until when they stay.
Item {
    id: root

    // As GuestFiles.batchOf() has it.
    required property var batch

    signal allPicked

    Column {
        anchors.left: parent.left
        anchors.right: pickAll.left
        anchors.rightMargin: 12
        anchors.bottom: parent.bottom
        anchors.bottomMargin: 14
        spacing: 2

        component Line: AppLabel {
            width: parent ? parent.width : 0
            elide: Text.ElideRight
            color: Theme.secondaryText
            font.pixelSize: 14
            font.weight: Font.Medium
        }

        Line {
            objectName: "guestName"
            text: root.batch.name ?? ""
            color: Theme.text
            font.pixelSize: 24
            font.weight: Font.ExtraBold
            font.letterSpacing: -0.5
            Accessible.role: Accessible.Heading
        }
        Line {
            objectName: "guestAlbum"
            text: root.batch.about ?? ""
        }
        Line {
            objectName: "guestTimes"
            text: root.batch.times ?? ""
        }
    }

    IconButton {
        id: pickAll
        objectName: "pickAllButton"
        anchors.right: parent.right
        anchors.bottom: parent.bottom
        anchors.bottomMargin: 14
        iconName: "select"
        tip: qsTr("Select all: %1").arg(root.batch.name ?? "")
        onClicked: root.allPicked()
    }
}
