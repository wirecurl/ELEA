import QtQuick
import QtQuick.Controls.Basic
import Elea

// A line between groups of rows in an AppMenu. A hidden one takes no room.
MenuSeparator {
    height: visible ? implicitHeight : 0
    topPadding: 4
    bottomPadding: 4
    contentItem: Rectangle {
        implicitHeight: 1
        color: Theme.surfaceBorder
    }
}
