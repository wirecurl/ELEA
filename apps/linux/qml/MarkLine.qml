import QtQuick
import QtQuick.Shapes
import Elea

// Lines over a photo, white on dark, which shows on any.
Shape {
    id: root

    // Each of points.
    required property var lines
    property bool dashed: false
    // Of something that is not held.
    property bool faint: false

    opacity: root.faint ? 0.7 : 1
    preferredRendererType: Shape.CurveRenderer

    ShapePath {
        strokeWidth: root.faint ? 2 : 3
        strokeColor: Theme.lineEdge
        fillColor: "transparent"
        PathMultiline { paths: root.lines }
    }
    ShapePath {
        strokeWidth: root.faint ? 1 : 1.5
        strokeColor: Theme.text
        strokeStyle: root.dashed ? ShapePath.DashLine : ShapePath.SolidLine
        dashPattern: [4, 3]
        fillColor: "transparent"
        PathMultiline { paths: root.lines }
    }
}
