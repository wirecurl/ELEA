pragma ComponentBehavior: Bound
import QtQuick
import QtQuick.Controls.Basic
import Elea

// A titled grid of cards, such as albums or people, below a header that stays put.
LibraryPage {
    id: root

    property string subtitle
    // Shown on the back button; empty for the first page of a section.
    property string backTitle
    property alias model: grid.model
    property alias delegate: grid.delegate
    property alias header: grid.header
    property alias footer: grid.footer
    // Cards are at least this wide; the grid fills the width with as many as fit.
    property real minimumCardWidth: 200
    // Height of a card's picture relative to its width.
    property real pictureRatio: 1
    // Room for what a card says below its picture.
    property real captionHeight: 66
    property string emptyText
    // What fills an empty page, below what it says.
    property alias emptyAction: emptyAction.data
    property alias gridVisible: grid.visible
    // What scrolls beneath the header, if not the grid.
    property Item underHeader: null
    // Controls at the right end of the header.
    property alias tools: tools.data
    readonly property int columns: Math.max(2, Math.floor(grid.width / root.minimumCardWidth))

    signal back()

    GridView {
        id: grid
        anchors.fill: parent
        anchors.leftMargin: Theme.margin - 8
        anchors.rightMargin: Theme.margin - 8
        topMargin: Theme.headerHeight + 8
        bottomMargin: 130
        cellWidth: Math.floor(width / root.columns)
        cellHeight: cellWidth * root.pictureRatio + root.captionHeight
        focus: true
        keyNavigationEnabled: true
        boundsBehavior: Flickable.StopAtBounds
        cacheBuffer: 600
        ScrollBar.vertical: PageScrollBar {}

        SmoothScroll { flickable: grid }
    }

    Column {
        anchors.centerIn: parent
        visible: grid.count === 0 && root.emptyText !== ""
        width: Math.min(420, parent.width - 2 * Theme.margin)
        spacing: 16

        AppLabel {
            width: parent.width
            horizontalAlignment: Text.AlignHCenter
            wrapMode: Text.Wrap
            text: root.emptyText
            color: Theme.secondaryText
            font.pixelSize: 15
        }
        Row {
            id: emptyAction
            anchors.horizontalCenter: parent.horizontalCenter
        }
    }

    Item {
        width: parent.width
        height: Theme.headerHeight

        HeaderGlass {
            anchors.fill: parent
            content: root.underHeader !== null ? root.underHeader : grid
            ground: root.ground
        }

        Row {
            id: tools
            anchors.right: parent.right
            anchors.rightMargin: Theme.margin + root.accountSpace
            anchors.verticalCenter: parent.verticalCenter
            spacing: 8
        }

        IconButton {
            id: backButton
            x: 16
            anchors.verticalCenter: parent.verticalCenter
            height: 44
            visible: root.backTitle !== ""
            iconName: "back"
            text: root.backTitle
            onClicked: root.back()
        }

        PageTitle {
            x: backButton.visible ? backButton.x + backButton.width + 12 : Theme.margin
            anchors.verticalCenter: parent.verticalCenter
            title: root.title
            detail: root.subtitle
        }
    }
    Shortcut { sequences: [StandardKey.Cancel]; enabled: root.current && root.backTitle !== ""; onActivated: root.back() }
}
