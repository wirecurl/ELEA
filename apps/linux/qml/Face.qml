import QtQuick
import Elea

// A person's face in a circle.
RoundedImage {
    id: root

    required property string personId

    radius: width / 2
    source: "image://asset/face/" + root.personId
    sourceSize: Qt.size(root.width * 2, root.height * 2)
}
