import QtQuick
import Elea

// What a small picture shows of a person in the photo of an editor, with their letter.
Item {
    id: root

    required property PhotoEditor editor
    // In pixels of the frame of the editor.
    required property rect cut
    required property string letter
    property bool pointed: false
    property real letterSize: 22
    readonly property real scaling: Math.min(root.width / root.cut.width, root.height / root.cut.height)

    Rectangle {
        anchors.fill: parent
        color: Theme.viewerBackground
        clip: true

        Item {
            x: root.width / 2 - (root.cut.x + root.cut.width / 2) * root.scaling
            y: root.height / 2 - (root.cut.y + root.cut.height / 2) * root.scaling
            scale: root.scaling
            transformOrigin: Item.TopLeft

            // Without its light and colour.
            Image {
                width: root.editor.photo.width
                height: root.editor.photo.height
                source: root.editor.original
                asynchronous: true
                mipmap: true
                transform: Matrix4x4 { matrix: root.editor.placing }
            }
        }
    }
    PersonLetter {
        anchors.left: parent.left
        anchors.bottom: parent.bottom
        anchors.margins: root.letterSize < 20 ? 1 : 3
        size: root.letterSize
        letter: root.letter
        pointed: root.pointed
    }
}
