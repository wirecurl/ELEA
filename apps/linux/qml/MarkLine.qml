import QtQuick
import QtQuick.Shapes
import Elea

// Lines over a photo, white on dark, which shows on any.
Shape {
    id: root

    // Each of points.
    required property var lines
    property bool dashed: false

    preferredRendererType: Shape.CurveRenderer

    ShapePath {
        strokeWidth: 3
        strokeColor: Theme.lineEdge
        fillColor: "transparent"
        PathMultiline { paths: root.lines }
    }
    ShapePath {
        strokeWidth: 1.5
        strokeColor: Theme.text
        strokeStyle: root.dashed ? ShapePath.DashLine : ShapePath.SolidLine
        dashPattern: [4, 3]
        fillColor: "transparent"
        PathMultiline { paths: root.lines }
    }
}
