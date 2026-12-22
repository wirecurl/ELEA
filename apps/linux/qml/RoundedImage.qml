import QtQuick
import Elea

// A picture cut to rounded corners, over a placeholder until it has loaded.
Item {
    id: root

    property alias source: picture.source
    property alias sourceSize: picture.sourceSize
    property real radius: 0
    property color placeholder: Theme.control
    readonly property alias status: picture.status
    readonly property bool ready: picture.status === Image.Ready

    Rectangle {
        anchors.fill: parent
        radius: root.radius
        color: root.placeholder
        opacity: root.ready ? 0 : 1
        Behavior on opacity { NumberAnimation { duration: Theme.fast } }
    }

    Image {
        id: picture
        anchors.fill: parent
        visible: false
        asynchronous: true
        mipmap: true
        fillMode: Image.PreserveAspectCrop
    }

    // Cuts the corners per pixel of the screen; a mask would cut them on a texture of its own
    // and lose their smooth edge.
    ShaderEffect {
        anchors.fill: parent
        property Item source: picture
        property size itemSize: Qt.size(width, height)
        property size paintedSize: Qt.size(Math.max(1, picture.paintedWidth), Math.max(1, picture.paintedHeight))
        property real radius: Math.min(root.radius, Math.min(width, height) / 2)
        fragmentShader: "qrc:/shaders/rounded.frag.qsb"
        opacity: root.ready ? 1 : 0
        Behavior on opacity { NumberAnimation { duration: Theme.fast } }
    }
}
