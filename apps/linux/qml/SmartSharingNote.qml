import QtQuick
import QtQuick.Controls.Basic
import Elea

// What sharing an album that fills itself means, or why this one cannot be shared.
Rectangle {
    id: root

    property bool blocked: false

    implicitHeight: texts.implicitHeight + 28
    radius: 14
    color: Theme.control

    Column {
        id: texts
        x: 16
        y: 14
        width: parent.width - 32
        spacing: 4

        Label {
            width: parent.width
            text: root.blocked ? qsTr("This album can’t be shared") : qsTr("This album fills itself")
            wrapMode: Text.Wrap
            color: Theme.text
            font.pixelSize: 14
            font.weight: Font.DemiBold
        }
        Label {
            width: parent.width
            text: root.blocked
                  ? qsTr("It leaves people or places out. If a face is not recognised or a place is missing, others would see the very photos you want to keep back.")
                  : qsTr("Whoever you share it with also sees every photo that matches later, without you looking at it first. That includes what others add to the shared library.")
            wrapMode: Text.Wrap
            color: Theme.secondaryText
            font.pixelSize: 13
        }
    }
}
