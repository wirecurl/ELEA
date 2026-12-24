pragma ComponentBehavior: Bound
import QtQuick
import QtQuick.Controls.Basic
import QtQuick.Layouts
import QtQuick.Shapes
import Elea

// Tone curves for all channels together and for each, with points that are dragged or moved by the arrow keys.
EditSection {
    id: root

    required property PhotoEditor editor
    readonly property var channels: [
        { value: EditCurve.Channel.All, label: qsTr("All"), color: Theme.text },
        { value: EditCurve.Channel.Red, label: qsTr("Red"), color: Theme.channelRed },
        { value: EditCurve.Channel.Green, label: qsTr("Green"), color: Theme.channelGreen },
        { value: EditCurve.Channel.Blue, label: qsTr("Blue"), color: Theme.channelBlue }
    ]
    property int channel: EditCurve.Channel.All
    // The point that the buttons are about.
    property int selected: 0
    readonly property color color: root.channels[root.channel].color
    readonly property real end: 255
    // How far an arrow key goes with Shift.
    readonly property real longStep: 10

    function remove(index: int) {
        if (index <= 0 || index >= curve.count - 1)
            return
        curve.remove(index)
        root.editor.settle()
        root.focusPoint(index - 1)
    }

    function focusPoint(index: int) {
        root.selected = index
        const point = points.itemAt(index)
        if (point !== null)
            point.forceActiveFocus(Qt.OtherFocusReason)
    }

    name: qsTr("Tone curve")
    changed: root.editor.curved
    onReset: {
        root.editor.resetSection(PhotoEditor.Section.Curves)
        root.selected = 0
    }

    EditCurve {
        id: curve
        editor: root.editor
        channel: root.channel
    }

    Flow {
        Layout.fillWidth: true
        spacing: 6

        Repeater {
            model: root.channels

            Choice {
                required property var modelData
                objectName: "channel" + modelData.value
                text: modelData.label
                chosen: root.channel === modelData.value
                fill: chosen ? Qt.rgba(1, 1, 1, 0.2) : "transparent"
                hoverFill: Theme.controlHover
                color: modelData.color
                onClicked: {
                    root.selected = 0
                    root.channel = modelData.value
                }
            }
        }
    }

    Rectangle {
        id: area
        objectName: "curveArea"
        Layout.fillWidth: true
        Layout.preferredHeight: width
        radius: 8
        color: Theme.control

        // From a place in the area to one of the curve.
        function across(x: real): real {
            return x / area.width * root.end
        }

        function up(y: real): real {
            return (1 - y / area.height) * root.end
        }

        Repeater {
            model: [0.25, 0.5, 0.75]

            Item {
                id: line
                required property real modelData
                anchors.fill: parent
                Rectangle { x: line.modelData * parent.width; width: 1; height: parent.height; color: Theme.hairline }
                Rectangle { y: line.modelData * parent.height; width: parent.width; height: 1; color: Theme.hairline }
            }
        }
        Shape {
            anchors.fill: parent
            preferredRendererType: Shape.CurveRenderer

            ShapePath {
                strokeColor: Theme.surfaceBorder
                strokeWidth: 1
                fillColor: "transparent"
                startX: 0
                startY: area.height
                PathLine { x: area.width; y: 0 }
            }
            ShapePath {
                strokeColor: root.color
                strokeWidth: 2
                fillColor: "transparent"
                joinStyle: ShapePath.RoundJoin
                PathPolyline {
                    path: curve.line.map(point => Qt.point(point.x / root.end * area.width, (1 - point.y / root.end) * area.height))
                }
            }
        }

        MouseArea {
            id: pointer

            // The one that is dragged; -1 for none.
            property int taken: -1

            anchors.fill: parent
            cursorShape: Qt.CrossCursor
            preventStealing: true

            onPressed: mouse => {
                const [x, y] = [area.across(mouse.x), area.up(mouse.y)]
                const near = area.across(12)
                let nearest = 0
                const distance = index => Math.hypot(curve.points[index].x - x, curve.points[index].y - y)
                for (let index = 1; index < curve.count; ++index) {
                    if (distance(index) < distance(nearest))
                        nearest = index
                }
                pointer.taken = distance(nearest) <= near ? nearest : curve.add(x, y)
                if (pointer.taken >= 0)
                    root.focusPoint(pointer.taken)
            }
            onPositionChanged: mouse => {
                if (pointer.taken >= 0)
                    curve.move(pointer.taken, area.across(mouse.x), area.up(mouse.y))
            }
            onReleased: pointer.drop()
            onCanceled: pointer.drop()
            onDoubleClicked: mouse => {
                const taken = pointer.taken
                pointer.drop()
                // The press before may have put it there.
                root.remove(taken)
            }

            function drop() {
                pointer.taken = -1
                root.editor.settle()
            }
        }

        Repeater {
            id: points
            model: curve.count

            Rectangle {
                id: point

                required property int index
                // While one is taken away the last may be there for a moment longer.
                readonly property point place: curve.points[point.index] ?? Qt.point(0, 0)
                readonly property string position: qsTr("%1 becomes %2").arg(Math.round(point.place.x)).arg(Math.round(point.place.y))

                function step(x: int, y: int, far: bool) {
                    const step = far ? root.longStep : 1
                    curve.move(point.index, point.place.x + x * step, point.place.y + y * step)
                    root.editor.settle()
                    point.Accessible.announce(point.position)
                }

                objectName: "point" + index
                x: point.place.x / root.end * area.width - width / 2
                y: (1 - point.place.y / root.end) * area.height - height / 2
                width: root.selected === point.index ? 13 : 10
                height: width
                radius: width / 2
                color: root.color
                border.width: 2
                border.color: point.activeFocus ? Theme.accent : Theme.surface
                activeFocusOnTab: true
                Accessible.role: Accessible.Grip
                Accessible.name: qsTr("Point %1").arg(point.index + 1)
                Accessible.description: point.position
                onActiveFocusChanged: if (point.activeFocus) root.selected = point.index

                Keys.onLeftPressed: event => point.step(-1, 0, event.modifiers & Qt.ShiftModifier)
                Keys.onRightPressed: event => point.step(1, 0, event.modifiers & Qt.ShiftModifier)
                Keys.onUpPressed: event => point.step(0, 1, event.modifiers & Qt.ShiftModifier)
                Keys.onDownPressed: event => point.step(0, -1, event.modifiers & Qt.ShiftModifier)
                Keys.onDeletePressed: root.remove(point.index)
                Keys.onPressed: event => {
                    if (event.key !== Qt.Key_Backspace)
                        return
                    root.remove(point.index)
                    event.accepted = true
                }
            }
        }
    }

    RowLayout {
        Layout.fillWidth: true
        spacing: 4

        Label {
            Layout.fillWidth: true
            text: qsTr("Click the curve to add a point. Arrow keys move one, Delete removes it.")
            wrapMode: Text.Wrap
            color: Theme.secondaryText
            font.pixelSize: 12
        }
        IconButton {
            objectName: "addPoint"
            iconName: "plus"
            tip: qsTr("Add a point")
            onClicked: {
                const added = curve.split()
                root.editor.settle()
                if (added >= 0)
                    root.focusPoint(added)
            }
        }
        IconButton {
            objectName: "removePoint"
            iconName: "minus"
            tip: qsTr("Remove the point")
            enabled: root.selected > 0 && root.selected < curve.count - 1
            onClicked: root.remove(root.selected)
        }
    }
}
