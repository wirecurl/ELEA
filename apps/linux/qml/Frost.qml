import QtQuick
import QtQuick.Effects

// A frosted panel over a shared, pre-blurred capture of the backdrop.
Item {
    id: root

    required property Item source
    required property Item backdrop
    property real radius: height / 2
    property color tint: Qt.rgba(0.06, 0.06, 0.07, 0.55)
    // Noise of about one colour step, which keeps the blur from banding without showing.
    property real grain: 0.004
    property real border: 0.16
    property point origin: Qt.point(0, 0)
    property bool shadow: true

    function updateOrigin() {
        origin = root.mapToItem(backdrop, 0, 0)
    }

    Component.onCompleted: updateOrigin()
    onXChanged: updateOrigin()
    onYChanged: updateOrigin()
    onWidthChanged: updateOrigin()
    onHeightChanged: updateOrigin()

    RectangularShadow {
        anchors.fill: parent
        visible: root.shadow
        radius: root.radius
        blur: 40
        offset.y: 12
        color: Qt.rgba(0, 0, 0, 0.45)
    }

    ShaderEffect {
        anchors.fill: parent
        property Item source: root.source
        property size viewSize: Qt.size(root.backdrop.width, root.backdrop.height)
        property point origin: root.origin
        property size itemSize: Qt.size(width, height)
        property real radius: Math.min(root.radius, Math.min(width, height) / 2)
        property color tint: root.tint
        property real grain: root.grain
        property real border: root.border
        fragmentShader: "qrc:/shaders/frost.frag.qsb"
    }
}
