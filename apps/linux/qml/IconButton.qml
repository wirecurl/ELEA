import QtQuick
import QtQuick.Controls.Basic

// A round tool button with an icon and an optional label.
ToolButton {
    id: control

    property string iconName
    property color color: Theme.text
    property color fill: "transparent"
    property color hoverFill: Theme.controlHover
    // White does not get lighter, only less transparent.
    readonly property color pressedFill: Qt.colorEqual(hoverFill, Theme.controlHover) ? Theme.controlPressed : Qt.lighter(hoverFill, 1.4)
    property string tip
    // For a button that opens what to choose from, and says what is chosen.
    property bool outlined: false
    readonly property color shownColor: enabled ? color : Qt.rgba(color.r, color.g, color.b, 0.35)

    implicitHeight: 40
    leftPadding: text !== "" ? 14 : 10
    rightPadding: text !== "" ? 16 : 10
    hoverEnabled: true
    focusPolicy: Qt.TabFocus
    display: text !== "" ? AbstractButton.TextBesideIcon : AbstractButton.IconOnly
    icon.source: iconName !== "" ? Theme.icon(iconName) : ""
    icon.color: shownColor
    icon.width: 19
    icon.height: 19
    spacing: 8
    font.pixelSize: 14
    font.weight: Font.Medium
    palette.buttonText: shownColor
    Accessible.name: tip !== "" ? tip : text

    ToolTip.text: tip
    ToolTip.visible: tip !== "" && hovered
    ToolTip.delay: 700

    background: Rectangle {
        implicitWidth: control.implicitHeight
        radius: height / 2
        color: control.down ? control.pressedFill : control.hovered ? control.hoverFill : control.fill
        border.width: control.visualFocus ? 2 : control.outlined ? 1 : 0
        border.color: control.visualFocus ? Theme.accent : Theme.outline
        Behavior on color { ColorAnimation { duration: 120 } }
    }
}
