import QtQuick
import QtQuick.Controls.Basic
import QtQuick.Layouts
import Elea

// Something that can be laid on a photo, as a picture of that photo with it and its name.
AbstractButton {
    id: root

    required property string name
    // Null until there is one.
    required property var picture
    required property bool chosen
    // Chosen, but not laid on yet.
    property bool awaited: false
    // Whether a long name goes on below instead of being cut off.
    property bool wraps: false

    hoverEnabled: true
    Accessible.role: Accessible.RadioButton
    Accessible.name: root.name
    Accessible.checkable: true
    Accessible.checked: root.chosen
    ToolTip.text: root.name
    ToolTip.visible: root.hovered && label.truncated
    ToolTip.delay: 700
    Keys.onReturnPressed: root.click()
    Keys.onEnterPressed: root.click()

    contentItem: ColumnLayout {
        spacing: 6

        Rectangle {
            Layout.fillWidth: true
            implicitHeight: width
            radius: 10
            color: Theme.control
            opacity: root.enabled ? 1 : 0.4

            StylePicture {
                anchors.fill: parent
                radius: parent.radius
                image: root.picture
            }
            Rectangle {
                anchors.fill: parent
                radius: parent.radius
                color: Theme.viewerBackground
                opacity: root.awaited ? 0.5 : 0
            }
            AppBusyIndicator {
                anchors.centerIn: parent
                running: root.awaited
            }
            Rectangle {
                anchors.fill: parent
                anchors.margins: -3
                radius: parent.radius + 3
                color: "transparent"
                border.width: 2
                border.color: root.visualFocus ? Theme.text : root.chosen ? Theme.accent
                              : root.hovered ? Theme.controlHover : "transparent"
            }
        }
        AppLabel {
            id: label
            Layout.fillWidth: true
            // Up to the next tile, for a long word.
            Layout.leftMargin: root.wraps ? -4 : 0
            Layout.rightMargin: Layout.leftMargin
            text: root.name
            wrapMode: root.wraps ? Text.Wrap : Text.NoWrap
            elide: Text.ElideRight
            horizontalAlignment: Text.AlignHCenter
            color: root.chosen ? Theme.text : Theme.secondaryText
            font.pixelSize: 12
            font.weight: root.chosen ? Font.DemiBold : Font.Normal
        }
    }
}
