pragma ComponentBehavior: Bound
import QtQuick
import Elea

// Lies over a photo, whose frame begins at `corner`, and paints in the chosen mask. The brush has a size on the screen, so
// a closer look is a finer one.
MouseArea {
    id: root

    required property MaskTool tool
    required property real scaling
    required property point corner
    // Pixels of the screen.
    readonly property real reach: {
        // It goes by the brush as well.
        const [, at] = [root.tool.brushSize, root.at(root.mouseX, root.mouseY)]
        return root.scaling > 0 ? root.tool.radiusAt(at, root.scaling) : 0
    }

    function at(x: real, y: real): point {
        return Qt.point((x - root.corner.x) / root.scaling, (y - root.corner.y) / root.scaling)
    }

    hoverEnabled: true
    preventStealing: true
    cursorShape: Qt.BlankCursor
    onPressed: mouse => {
        root.forceActiveFocus(Qt.MouseFocusReason)
        root.tool.beginStroke(root.at(mouse.x, mouse.y), root.scaling)
    }
    onPositionChanged: mouse => {
        if (root.pressed)
            root.tool.goTo(root.at(mouse.x, mouse.y))
    }
    onReleased: root.tool.endStroke(true)
    onCanceled: root.tool.endStroke(false)

    component Ring: Rectangle {
        required property real reach

        x: root.mouseX - reach
        y: root.mouseY - reach
        width: 2 * reach
        height: 2 * reach
        radius: reach
        color: "transparent"
        border.color: Theme.text
    }

    Item {
        anchors.fill: parent
        visible: root.containsMouse || root.pressed

        Ring {
            reach: root.reach + 0.75
            border.width: 3
            border.color: Theme.lineEdge
        }
        Ring {
            objectName: "ring"
            reach: root.reach
            border.width: 1.5
        }
        // Up to here it paints all of it.
        Ring {
            visible: root.tool.softness > 0
            reach: root.reach * (1 - root.tool.softness / 200)
            border.width: 1
            opacity: 0.55
        }
    }
}
