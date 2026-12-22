import QtQuick
import QtQuick.Controls.Basic
import Elea

// The scroll bar of a page: it runs from below the header, which the content scrolls beneath.
ScrollBar {
    property real headerHeight: Theme.headerHeight

    topPadding: headerHeight + 4
    bottomPadding: 8
}
