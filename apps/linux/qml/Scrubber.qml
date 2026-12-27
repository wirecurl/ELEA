pragma ComponentBehavior: Bound
import QtQuick
import Elea

// Years along the scrollable range; dragging jumps straight to any point in time.
Item {
    id: root

    required property Timeline timeline
    property color textColor: "#ffffff"
    property color mutedColor: Qt.rgba(1, 1, 1, 0.5)
    property color thumbColor: "#ffffff"
    property color thumbTextColor: "#000000"
    property bool autoHide: false
    // The strip along the right edge that takes the mouse; the years reach further in, over the
    // photos, and only show, so a click there still opens a photo.
    property real reach: 32
    readonly property bool engaged: area.containsMouse || area.pressed
    // The pointer rests on the strip and shows where a click would land.
    readonly property bool aiming: area.containsMouse && !area.pressed
    readonly property real track: height - 24

    implicitWidth: 64
    opacity: !autoHide || engaged || timeline.moving ? 1 : 0
    Behavior on opacity { NumberAnimation { duration: 260; easing.type: Easing.OutCubic } }

    // Labels that would collide are left out.
    readonly property var labels: {
        const shown = []
        let last = -1e9
        for (const mark of timeline.yearMarks) {
            const y = mark.fraction * track
            if (y - last < 18)
                continue
            shown.push({ year: mark.year, y: y })
            last = y
        }
        return shown
    }

    Repeater {
        model: root.labels
        Text {
            id: year
            required property var modelData
            anchors.right: parent.right
            anchors.rightMargin: 24
            y: year.modelData.y + 12 - height / 2
            text: year.modelData.year
            textFormat: Text.PlainText
            color: root.mutedColor
            font.pixelSize: 11
            font.weight: Font.Medium
            font.features: { "tnum": 1 }
        }
    }

    Rectangle {
        id: tick
        anchors.right: parent.right
        anchors.rightMargin: 16
        y: root.timeline.scrollFraction * root.track + 12 - height / 2
        width: 3
        height: 22
        radius: 1.5
        color: root.thumbColor
    }

    Rectangle {
        anchors.right: tick.left
        anchors.rightMargin: 8
        anchors.verticalCenter: tick.verticalCenter
        width: label.implicitWidth + 20
        height: 26
        radius: 13
        color: root.thumbColor
        opacity: (root.engaged || root.timeline.moving) && !root.aiming ? 1 : 0
        Behavior on opacity { NumberAnimation { duration: 180 } }

        Text {
            id: label
            anchors.centerIn: parent
            text: root.timeline.assets ? root.timeline.assets.monthText(root.timeline.topIndex) : ""
            textFormat: Text.PlainText
            color: root.thumbTextColor
            font.pixelSize: 12
            font.weight: Font.DemiBold
        }
    }

    Rectangle {
        id: aim
        readonly property real fraction: Math.max(0, Math.min(1, (area.mouseY - 12) / root.track))
        anchors.right: parent.right
        anchors.rightMargin: 12
        y: aim.fraction * root.track + 12 - height / 2
        width: 11
        height: 2
        radius: 1
        color: root.thumbColor
        opacity: root.aiming ? 1 : 0
        Behavior on opacity { NumberAnimation { duration: 180 } }
    }

    Rectangle {
        anchors.right: aim.left
        anchors.rightMargin: 8
        anchors.verticalCenter: aim.verticalCenter
        width: aimLabel.implicitWidth + 20
        height: 26
        radius: 13
        color: Theme.surface
        border.width: 1
        border.color: Theme.surfaceBorder
        opacity: aim.opacity

        Text {
            id: aimLabel
            readonly property int index: root.aiming ? root.timeline.topIndexAtFraction(aim.fraction) : -1
            anchors.centerIn: parent
            text: aimLabel.index >= 0 && root.timeline.assets ? root.timeline.assets.monthText(aimLabel.index) : ""
            textFormat: Text.PlainText
            color: root.textColor
            font.pixelSize: 12
            font.weight: Font.DemiBold
        }
    }

    MouseArea {
        id: area
        anchors.top: parent.top
        anchors.bottom: parent.bottom
        anchors.right: parent.right
        width: root.reach
        hoverEnabled: true
        preventStealing: true
        cursorShape: Qt.PointingHandCursor
        onPressed: mouse => root.timeline.scrollToFraction((mouse.y - 12) / root.track)
        onPositionChanged: mouse => {
            if (pressed)
                root.timeline.scrollToFraction((mouse.y - 12) / root.track)
        }
    }
}
