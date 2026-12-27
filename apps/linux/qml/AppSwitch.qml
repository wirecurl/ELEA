import QtQuick
import QtQuick.Controls.Basic
import Elea

// A switch in the look of the app.
Switch {
    id: root

    leftPadding: 0
    spacing: 10
    font.pixelSize: 14
    Accessible.name: text

    indicator: Rectangle {
        x: root.leftPadding
        y: root.topPadding + (root.availableHeight - height) / 2
        implicitWidth: 40
        implicitHeight: 24
        radius: height / 2
        color: root.checked ? (root.hovered || root.down ? Qt.lighter(Theme.accent, 1.15) : Theme.accent)
                            : root.hovered || root.down ? Theme.trackHover : Theme.track
        opacity: root.enabled ? 1 : 0.4
        Behavior on color { ColorAnimation { duration: 120 } }

        Rectangle {
            x: 3 + root.visualPosition * (parent.width - width - 6)
            anchors.verticalCenter: parent.verticalCenter
            width: 18
            height: 18
            radius: 9
            color: Theme.text
            // While it is dragged it stays under the pointer.
            Behavior on x {
                enabled: !root.down
                NumberAnimation { duration: 120; easing.type: Easing.OutCubic }
            }
        }
        Rectangle {
            anchors.fill: parent
            anchors.margins: -4
            radius: height / 2
            visible: root.visualFocus
            color: "transparent"
            border.width: 2
            border.color: Theme.accent
        }
    }
    contentItem: AppLabel {
        leftPadding: root.text !== "" ? root.indicator.width + root.spacing : 0
        verticalAlignment: Text.AlignVCenter
        text: root.text
        font: root.font
        color: root.enabled ? Theme.text : Theme.tertiaryText
        elide: Text.ElideRight
    }
}
