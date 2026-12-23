pragma ComponentBehavior: Bound
import QtQuick
import QtQuick.Controls.Basic
import Elea

// Finds people, places and albums by name while typing, and photos by what is in them once the
// search is sent to the server.
LibraryPage {
    id: root

    readonly property string query: field.text.trim()

    title: qsTr("Search")

    function searchPhotos() {
        if (root.query !== "")
            root.opened(Assets.Search, root.query, qsTr("“%1”").arg(root.query))
    }

    Suggestions {
        id: suggestions
        query: root.query
        allPeople: Library.people.filter(person => !person.hidden)
        allPlaces: Library.places
        allAlbums: Library.albums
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

            Label {
                x: 8
                width: Math.min(520, parent.width - 16)
                visible: root.query === ""
                wrapMode: Text.Wrap
                text: qsTr("Search for what is in your photos, like “beach” or “birthday cake”, or for a person, place or album.")
                color: Theme.secondaryText
                font.pixelSize: 15
            }

            ItemDelegate {
                id: photos
                width: Math.min(560, parent.width)
                visible: root.query !== ""
                leftPadding: 16
                rightPadding: 16
                topPadding: 12
                bottomPadding: 12
                hoverEnabled: true
                icon.source: Theme.icon("photos")
                icon.color: Theme.text
                text: qsTr("Photos matching “%1”").arg(root.query)
                font.pixelSize: 15
                font.weight: Font.DemiBold
                palette.text: Theme.text
                palette.buttonText: Theme.text
                onClicked: root.searchPhotos()

                background: Rectangle {
                    radius: 12
                    color: photos.down ? Theme.controlHover : photos.hovered ? Theme.controlHover : Theme.control
                    border.width: photos.visualFocus ? 2 : 0
                    border.color: Theme.accent
                }
            }

            Section {
                title: qsTr("People")
                model: suggestions.people

                Card {
                    required property var modelData
                    width: 128
                    round: true
                    source: "image://asset/face/" + modelData.id
                    caption: modelData.name
                    onClicked: root.opened(Assets.Person, modelData.id, modelData.name)
                }
            }

            Section {
                title: qsTr("Places")
                model: suggestions.places

                Card {
                    required property var modelData
                    width: 184
                    source: "image://asset/" + modelData.cover + "/large"
                    caption: modelData.city
                    detail: [modelData.country, qsTr("%Ln item(s)", "", modelData.count)].filter(part => part !== "").join("  ·  ")
                    onClicked: root.opened(Assets.Place, modelData.city, modelData.city)
                }
            }

            Section {
                title: qsTr("Albums")
                model: suggestions.albums

                Card {
                    required property var modelData
                    width: 184
                    source: modelData.cover >= 0 ? "image://asset/" + modelData.cover + "/large" : ""
                    caption: modelData.name
                    detail: qsTr("%Ln item(s)", "", modelData.count)
                    onClicked: root.opened(Assets.Album, modelData.id, modelData.name)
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

        Label {
            x: Theme.margin
            height: Theme.headerHeight
            verticalAlignment: Text.AlignVCenter
            text: root.title
            color: Theme.text
            font.pixelSize: 22
            font.weight: Font.ExtraBold
            font.letterSpacing: -0.5
        }

        TextField {
            id: field
            x: Theme.margin
            y: Theme.headerHeight
            width: Math.min(560, parent.width - 2 * Theme.margin)
            height: 48
            focus: true
            leftPadding: 46
            rightPadding: 16
            placeholderText: qsTr("Photos, people, places, albums")
            placeholderTextColor: Theme.tertiaryText
            color: Theme.text
            selectionColor: Theme.accent
            selectedTextColor: Theme.text
            font.pixelSize: 16
            Accessible.name: qsTr("Search")
            onAccepted: root.searchPhotos()
            Keys.onEscapePressed: clear()

            background: Rectangle {
                radius: 12
                color: Theme.control
                border.width: field.activeFocus ? 2 : 0
                border.color: Theme.accent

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

    // A titled row of matches that wraps; hidden without any.
    component Section: Column {
        id: section

        required property string title
        property alias model: repeater.model
        default property alias delegate: repeater.delegate

        width: parent.width
        visible: repeater.count > 0
        spacing: 4

        Label {
            x: 8
            text: section.title
            color: Theme.text
            font.pixelSize: 18
            font.weight: Font.Bold
        }

        Flow {
            width: parent.width

            Repeater {
                id: repeater
            }
        }
    }
}
