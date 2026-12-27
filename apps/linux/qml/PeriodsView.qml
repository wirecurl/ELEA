pragma ComponentBehavior: Bound
import QtQuick
import QtQuick.Controls.Basic
import Elea

// The library as one card per year or month, each with a photo that stands for it.
GridView {
    id: root

    required property Assets assets
    required property int span
    // Cards are at least this wide; the grid fills the width with as many as fit.
    property real minimumCardWidth: span === Assets.Year ? 520 : 340
    readonly property int columns: Math.max(1, Math.floor(width / minimumCardWidth))
    // [{index, count}] of each period, newest first.
    property var periods: []

    signal chosen(int index)

    // Scrolls to the card of the period holding the asset.
    function showPeriodOf(index) {
        const card = periods.findIndex(period => index >= period.index && index < period.index + period.count)
        if (card < 0)
            return
        positionViewAtIndex(card, GridView.Beginning)
        // That puts the card at the very top, beneath the header.
        contentY = Math.max(contentY - topMargin, originY - topMargin)
    }

    function load() {
        periods = assets.sections(span)
    }

    Component.onCompleted: load()
    Connections {
        target: root.assets
        function onReset() { root.load() }
    }

    model: periods
    topMargin: Theme.headerHeight + 8
    leftMargin: Theme.margin - 6
    rightMargin: Theme.margin - 6
    bottomMargin: 130
    cellWidth: Math.floor((width - leftMargin - rightMargin) / columns)
    cellHeight: Math.round(cellWidth * (span === Assets.Year ? 0.62 : 0.72))
    boundsBehavior: Flickable.StopAtBounds
    cacheBuffer: 800
    keyNavigationEnabled: true
    ScrollBar.vertical: PageScrollBar {}

    SmoothScroll { flickable: root }

    delegate: AbstractButton {
        id: card

        required property var modelData
        readonly property int first: card.modelData.index

        width: GridView.view.cellWidth
        height: GridView.view.cellHeight
        padding: 6
        hoverEnabled: true
        Accessible.name: title.text
        onClicked: root.chosen(card.first)

        contentItem: Item {
            RoundedImage {
                anchors.fill: parent
                radius: Theme.pictureRadius
                source: Library.imageSource(root.assets.assetKey(root.assets.coverIndex(card.first, root.span)), "large")
                sourceSize: Qt.size(768, 768)
            }

            // Keeps the title readable on bright photos.
            Rectangle {
                anchors.bottom: parent.bottom
                width: parent.width
                height: Math.min(parent.height, 130)
                radius: Theme.pictureRadius
                gradient: Gradient {
                    GradientStop { position: 0; color: "transparent" }
                    GradientStop { position: 1; color: Qt.rgba(0, 0, 0, 0.6) }
                }
            }

            Rectangle {
                anchors.fill: parent
                radius: Theme.pictureRadius
                color: "#ffffff"
                opacity: card.down ? 0.16 : card.hovered ? 0.08 : 0
                border.width: card.visualFocus ? 3 : 0
                border.color: Theme.accent
                Behavior on opacity { NumberAnimation { duration: 120 } }
            }

            Column {
                anchors.left: parent.left
                anchors.right: parent.right
                anchors.bottom: parent.bottom
                anchors.margins: 16
                spacing: 2

                AppLabel {
                    id: title
                    width: parent.width
                    text: root.assets.dateText(card.first, root.span)
                    elide: Text.ElideRight
                    color: Theme.text
                    style: Text.Raised
                    styleColor: Qt.rgba(0, 0, 0, 0.35)
                    font.pixelSize: root.span === Assets.Year ? 34 : 22
                    font.weight: Font.ExtraBold
                    font.letterSpacing: -0.5
                }
                AppLabel {
                    width: parent.width
                    text: [root.assets.placesText(card.first, root.span), qsTr("%Ln item(s)", "", card.modelData.count)].filter(part => part !== "").join("  ·  ")
                    elide: Text.ElideRight
                    color: Qt.rgba(1, 1, 1, 0.85)
                    font.pixelSize: 13
                    font.weight: Font.Medium
                }
            }
        }

        background: null
    }
}
