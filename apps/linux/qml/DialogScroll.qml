import QtQuick
import QtQuick.Controls.Basic

// What a dialog holds when that may be higher than the window: it scrolls, and a bar beside it says so.
ControlsPage {
    id: root

    // Of the window.
    required property real room

    // The title and the buttons take 128 of the room, and the rest is around the dialog.
    implicitHeight: Math.min(contentHeight, room - 160)
    // As far as the frame of a switch with the focus reaches, and the ground of an icon at the end of a row.
    leftPadding: -slack
    rightPadding: -slack

    ScrollBar.vertical: ScrollBar {
        parent: root
        x: root.width + root.slack
        height: root.height
        policy: root.contentHeight > root.height ? ScrollBar.AlwaysOn : ScrollBar.AlwaysOff
    }
}
