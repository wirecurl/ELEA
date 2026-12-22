pragma ComponentBehavior: Bound
import QtQuick
import Elea

// A choice between a few views as a row of pills; the lit one slides to the current choice.
Rectangle {
    id: root

    // [{value, label}], value an int.
    required property list<var> options
    required property int current

    signal chosen(int value)

    width: row.implicitWidth + 8
    height: 44
    radius: height / 2
    color: Theme.control

    Rectangle {
        id: lit
        readonly property Item target: {
            for (let i = 0; i < segments.count; ++i) {
                const segment = segments.itemAt(i) as IconButton
                if (segment !== null && root.options[i].value === root.current)
                    return segment
            }
            return null
        }
        visible: target !== null
        x: target !== null ? row.x + target.x : 0
        y: row.y
        width: target !== null ? target.width : 0
        height: 36
        radius: height / 2
        color: Qt.rgba(1, 1, 1, 0.16)
        Behavior on x { NumberAnimation { duration: Theme.slow; easing.type: Easing.OutCubic } }
        Behavior on width { NumberAnimation { duration: Theme.slow; easing.type: Easing.OutCubic } }
    }

    Row {
        id: row
        anchors.centerIn: parent
        // Keeps a hovered pill from running into the lit one.
        spacing: 6

        Repeater {
            id: segments
            model: root.options

            IconButton {
                id: segment
                required property var modelData
                height: 36
                text: segment.modelData.label
                // Fainter than the lit pill, so the two never read as one.
                hoverFill: Qt.rgba(1, 1, 1, 0.06)
                Accessible.checked: segment.modelData.value === root.current
                onClicked: root.chosen(segment.modelData.value)
            }
        }
    }
}
