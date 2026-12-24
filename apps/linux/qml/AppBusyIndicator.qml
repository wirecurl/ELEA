import QtQuick
import QtQuick.Controls.Basic
import QtQuick.Shapes
import Elea

// A turning arc while something is on its way.
BusyIndicator {
    id: root

    padding: 0

    contentItem: Item {
        implicitWidth: 28
        implicitHeight: 28
        opacity: root.running ? 1 : 0
        Behavior on opacity { OpacityAnimator { duration: Theme.fast } }

        // Not the content itself, since a Shape takes the size of its path for its implicit one.
        Shape {
            id: arc

            readonly property real thickness: Math.max(2, width / 12)

            anchors.fill: parent
            preferredRendererType: Shape.CurveRenderer

            RotationAnimator on rotation {
                running: root.running && root.visible
                from: 0
                to: 360
                duration: 900
                loops: Animation.Infinite
            }

            ShapePath {
                strokeColor: Theme.secondaryText
                strokeWidth: arc.thickness
                fillColor: "transparent"
                capStyle: ShapePath.RoundCap

                PathAngleArc {
                    centerX: arc.width / 2
                    centerY: arc.height / 2
                    radiusX: (arc.width - arc.thickness) / 2
                    radiusY: (arc.height - arc.thickness) / 2
                    startAngle: -90
                    sweepAngle: 270
                }
            }
        }
    }
}
