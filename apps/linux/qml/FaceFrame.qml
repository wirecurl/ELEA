pragma ComponentBehavior: Bound
import QtQuick
import QtQuick.Shapes
import Elea

// The frame of a face, light on dark so it shows on any photo; dashed around somebody without a name.
Shape {
    id: root

    property bool dashed: false
    property real strokeWidth: 1.5

    component Outline: ShapePath {
        id: outline
        property real inset: 0
        fillColor: "transparent"

        PathRectangle {
            x: outline.inset
            y: outline.inset
            width: Math.max(0, root.width - 2 * outline.inset)
            height: Math.max(0, root.height - 2 * outline.inset)
            radius: Math.min(8, width / 2, height / 2)
        }
    }

    preferredRendererType: Shape.CurveRenderer

    Outline {
        strokeWidth: root.strokeWidth + 2
        strokeColor: Qt.rgba(0, 0, 0, 0.45)
    }
    Outline {
        strokeWidth: root.strokeWidth
        strokeColor: Theme.text
        strokeStyle: root.dashed ? ShapePath.DashLine : ShapePath.SolidLine
        dashPattern: [4, 3]
    }
}
