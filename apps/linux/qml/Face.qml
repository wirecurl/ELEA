import QtQuick
import Elea

// A person's face in a circle.
RoundedImage {
    id: root

    required property string face

    radius: width / 2
    source: Library.faceSource(root.face)
    sourceSize: Qt.size(root.width * 2, root.height * 2)
}
