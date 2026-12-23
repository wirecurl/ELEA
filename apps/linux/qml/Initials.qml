import QtQuick
import QtQuick.Controls.Basic

// Stands in for the picture of a person: a disc with their initials.
Rectangle {
    id: root

    required property string name

    implicitWidth: 40
    implicitHeight: 40
    radius: width / 2

    Label {
        anchors.centerIn: parent
        text: root.name.split(/\s+/).filter(part => part !== "").slice(0, 2).map(part => part[0]).join("").toUpperCase()
        color: "#ffffff"
        font.pixelSize: Math.round(root.height * 0.38)
        font.weight: Font.Bold
    }
}
