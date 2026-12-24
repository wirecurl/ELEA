pragma ComponentBehavior: Bound
import QtQuick
import QtQuick.Shapes
import Elea

// How much of the photo is how bright in each channel, as it is shown.
Rectangle {
    id: root

    required property PhotoEditor editor
    readonly property var areas: root.editor.histogram

    implicitHeight: 72
    radius: 8
    color: Theme.control
    clip: true
    Accessible.role: Accessible.Graphic
    Accessible.name: qsTr("Histogram")

    component Channel: Shape {
        id: channel

        required property int index
        required property color color

        anchors.fill: parent
        opacity: 0.6
        visible: root.areas.length > channel.index
        preferredRendererType: Shape.CurveRenderer

        ShapePath {
            strokeWidth: -1
            fillColor: channel.color
            scale: Qt.size(channel.width, channel.height)
            PathPolyline { path: channel.visible ? root.areas[channel.index] : [] }
        }
    }

    Channel { index: 0; color: Theme.channelRed }
    Channel { index: 1; color: Theme.channelGreen }
    Channel { index: 2; color: Theme.channelBlue }
}
