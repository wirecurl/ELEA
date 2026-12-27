pragma ComponentBehavior: Bound
import QtQuick
import QtQuick.Controls.Basic
import Elea

// Picks the face a person is shown by.
AppDialog {
    id: root

    property string name
    property var faces: []
    // The face shown now.
    property string cover
    property string picked

    signal chosen(string face)

    title: qsTr("Choose cover photo")
    acceptText: qsTr("Choose")
    acceptable: root.picked !== root.cover
    onAboutToShow: root.picked = root.cover
    onAccepted: root.chosen(root.picked)

    contentItem: Column {
        spacing: 14

        AppLabel {
            width: 480
            text: qsTr("The face %1 is shown by.").arg(root.name)
            wrapMode: Text.Wrap
            color: Theme.secondaryText
            font.pixelSize: 14
        }

        GridView {
            id: grid
            width: 480
            height: Math.min(contentHeight, 3.5 * cellHeight)
            cellWidth: 96
            cellHeight: 96
            clip: true
            focus: true
            keyNavigationEnabled: true
            boundsBehavior: Flickable.StopAtBounds
            model: root.faces
            ScrollBar.vertical: ScrollBar {}

            delegate: FaceButton {
                required property string modelData
                required property int index
                width: grid.cellWidth
                face: modelData
                number: index + 1
                checked: modelData === root.picked
                onClicked: root.picked = modelData
            }
        }
    }
}
