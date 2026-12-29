import QtQuick
import QtQuick.Controls.Basic
import QtQuick.Layouts
import Elea

// Controls under a name that opens them. With settings of their own, a button beside it sets those back, and once open
// there may be another.
ColumnLayout {
    id: root

    required property string name
    property bool changed: false
    property alias open: opener.checked
    default property alias content: body.data
    property alias beside: tools.data

    signal reset()

    spacing: 6

    Rectangle {
        Layout.fillWidth: true
        implicitHeight: 1
        color: Theme.hairline
    }
    RowLayout {
        Layout.fillWidth: true
        spacing: 4

        Button {
            id: opener
            objectName: "opener"
            Layout.fillWidth: true
            // The name in line with those of the sliders.
            Layout.leftMargin: -leftPadding
            implicitHeight: 40
            leftPadding: 8
            rightPadding: 8
            checkable: true
            hoverEnabled: true
            focusPolicy: Qt.TabFocus
            text: root.name
            Accessible.role: Accessible.Button
            Accessible.name: root.changed ? qsTr("%1, changed").arg(root.name) : root.name
            Accessible.expandable: true
            Accessible.expanded: opener.checked

            contentItem: RowLayout {
                spacing: 8

                AppLabel {
                    text: opener.text
                    color: Theme.text
                    font.pixelSize: 14
                    font.weight: Font.Medium
                }
                Rectangle {
                    visible: root.changed
                    implicitWidth: 6
                    implicitHeight: 6
                    radius: 3
                    color: Theme.accent
                }
                Item { Layout.fillWidth: true }
                Image {
                    source: Theme.icon("next")
                    sourceSize: Qt.size(16, 16)
                    rotation: opener.checked ? 90 : 0
                    Behavior on rotation { NumberAnimation { duration: Theme.fast } }
                }
            }
            background: Rectangle {
                radius: 10
                color: opener.down ? Theme.controlPressed : opener.hovered ? Theme.controlHover : "transparent"
                border.width: opener.visualFocus ? 2 : 0
                border.color: Theme.accent
            }
        }
        RowLayout {
            id: tools
            visible: opener.checked
        }
        IconButton {
            objectName: "resetSection"
            visible: root.changed
            iconName: "reset"
            tip: qsTr("Set back: %1").arg(root.name)
            onClicked: {
                root.reset()
                // The button is gone with what it reset.
                opener.forceActiveFocus(Qt.OtherFocusReason)
            }
        }
    }
    ColumnLayout {
        id: body
        Layout.fillWidth: true
        Layout.bottomMargin: 8
        visible: opener.checked
        spacing: 6
    }
}
