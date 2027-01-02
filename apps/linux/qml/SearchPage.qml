pragma ComponentBehavior: Bound
import QtQuick
import QtQuick.Controls.Basic
import Elea

// Finds people, places, albums and collections by name while typing, and photos by what is in them
// once the search is sent to the server.
LibraryPage {
    id: root

    readonly property string query: field.text.trim()

    title: qsTr("Search")

    function searchPhotos() {
        if (search.id !== "")
            root.opened(Assets.Search, search.id, search.title)
    }

    function clearFilters() {
        search.clearFilters()
    }

    PhotoQuery {
        id: search
        text: root.query
        takesCollections: Library.collectionsState === Library.Collections.Known
        takesLabels: Library.filtersLabels && Library.tellsLabels
    }
    SearchFiltersDialog {
        id: filtersDialog
        objectName: "filtersDialog"
        query: search
        onClosed: field.forceActiveFocus()
    }

    Suggestions {
        id: suggestions
        query: root.query
        allPeople: Library.people.filter(person => !person.hidden)
        allPlaces: Library.places
        allAlbums: Library.albums
        allCollections: Library.collections
    }

    Flickable {
        id: results
        anchors.fill: parent
        topMargin: Theme.headerHeight + 76
        bottomMargin: 130
        contentWidth: width
        contentHeight: content.height
        boundsBehavior: Flickable.StopAtBounds
        ScrollBar.vertical: PageScrollBar { headerHeight: Theme.headerHeight + 76 }

        SmoothScroll { flickable: results }

        Column {
            id: content
            x: Theme.margin - 8
            width: results.width - 2 * x
            spacing: 28

            Flow {
                x: 8
                width: parent.width - 16
                visible: search.filters.length > 0
                spacing: 6

                Repeater {
                    model: search.filters

                    KeywordChip {
                        id: filter
                        required property int index
                        required property string modelData
                        objectName: "filter"
                        removable: true
                        text: filter.modelData
                        onClicked: search.remove(filter.index)
                    }
                }
            }

            AppLabel {
                x: 8
                width: Math.min(520, parent.width - 16)
                visible: search.id === ""
                wrapMode: Text.Wrap
                text: qsTr("Search for what is in your photos, like “beach” or “birthday cake”, or for a person, place or album.")
                color: Theme.secondaryText
                font.pixelSize: 15
            }

            ItemDelegate {
                id: photos
                width: Math.min(560, parent.width)
                visible: search.id !== ""
                leftPadding: 16
                rightPadding: 16
                topPadding: 12
                bottomPadding: 12
                hoverEnabled: true
                Accessible.name: text
                text: qsTr("Photos matching %1").arg(search.title)
                font.pixelSize: 15
                font.weight: Font.DemiBold
                onClicked: root.searchPhotos()

                contentItem: Item {
                    implicitHeight: Math.max(picture.height, words.implicitHeight)

                    Image {
                        id: picture
                        anchors.verticalCenter: parent.verticalCenter
                        source: Theme.icon("photos")
                        sourceSize: Qt.size(24, 24)
                    }
                    AppLabel {
                        id: words
                        anchors.left: picture.right
                        anchors.leftMargin: photos.spacing
                        anchors.right: parent.right
                        anchors.verticalCenter: parent.verticalCenter
                        text: photos.text
                        font: photos.font
                        color: Theme.text
                        elide: Text.ElideRight
                    }
                }

                background: Rectangle {
                    radius: 12
                    color: photos.down ? Theme.controlHover : photos.hovered ? Theme.controlHover : Theme.control
                    border.width: photos.visualFocus ? 2 : 0
                    border.color: Theme.accent
                }
            }

            CardSection {
                width: parent.width
                title: qsTr("People")
                model: suggestions.people

                Card {
                    required property var modelData
                    width: 128
                    round: true
                    source: Library.faceSource(modelData.cover)
                    caption: modelData.name
                    onClicked: root.opened(Assets.Person, modelData.id, modelData.name)
                }
            }

            CardSection {
                width: parent.width
                title: qsTr("Places")
                model: suggestions.places

                Card {
                    required property var modelData
                    width: 184
                    source: Library.imageSource(modelData.cover, "large")
                    caption: modelData.name
                    detail: [modelData.country, qsTr("%Ln item(s)", "", modelData.count)].filter(part => part !== "").join("  ·  ")
                    onClicked: root.opened(Assets.Place, modelData.city, modelData.name)
                }
            }

            CardSection {
                width: parent.width
                title: qsTr("Albums")
                model: suggestions.albums

                Card {
                    required property var modelData
                    width: 184
                    source: Library.imageSource(modelData.cover, "large")
                    caption: modelData.name
                    detail: qsTr("%Ln item(s)", "", modelData.count)
                    onClicked: root.opened(Assets.Album, modelData.id, modelData.name)
                }
            }

            CardSection {
                width: parent.width
                title: qsTr("Collections")
                model: suggestions.collections

                Card {
                    required property var modelData
                    width: 184
                    source: modelData.cover
                    caption: modelData.name
                    detail: qsTr("%Ln item(s)", "", modelData.count)
                    onClicked: root.opened(Assets.Collection, modelData.id, modelData.name)
                }
            }
        }
    }

    Item {
        width: parent.width
        height: Theme.headerHeight + 76

        HeaderGlass {
            anchors.fill: parent
            content: results
            ground: root.ground
        }

        AppLabel {
            x: Theme.margin
            height: Theme.headerHeight
            verticalAlignment: Text.AlignVCenter
            text: root.title
            color: Theme.text
            font.pixelSize: 22
            font.weight: Font.ExtraBold
            font.letterSpacing: -0.5
        }

        AppTextField {
            id: field
            x: Theme.margin
            y: Theme.headerHeight
            width: Math.min(560, parent.width - 2 * Theme.margin)
            height: 48
            focus: true
            leftPadding: 46
            rightPadding: filtersButton.visible ? filtersButton.width + 12 : 16
            placeholderText: qsTr("Photos, people, places, albums")
            font.pixelSize: 16
            Accessible.name: qsTr("Search")
            onAccepted: root.searchPhotos()
            Keys.onEscapePressed: clear()

            // Lit while the search leaves something out.
            IconButton {
                id: filtersButton
                objectName: "filtersButton"
                anchors.right: parent.right
                anchors.rightMargin: 6
                anchors.verticalCenter: parent.verticalCenter
                width: 36
                height: 36
                visible: search.takesFilters
                iconName: "filter"
                fill: search.filters.length > 0 ? Theme.accent : "transparent"
                tip: qsTr("Filters")
                onClicked: filtersDialog.open()

                // Not the one of the text beneath.
                HoverHandler { cursorShape: Qt.ArrowCursor }
            }

            background: FieldGround {
                radius: 12
                hovered: field.hovered && !field.activeFocus
                focused: field.activeFocus

                Image {
                    x: 15
                    anchors.verticalCenter: parent.verticalCenter
                    width: 19
                    height: 19
                    source: Theme.icon("search")
                    sourceSize: Qt.size(19, 19)
                    opacity: 0.7
                }
            }
        }
    }
}
